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

"""Unit tests for Vitruvian Hub's vitruvian_pagerduty plugin.

`pdctl` is faked with small shell scripts in a temporary folder (pointed to by
PDCTL_BIN), so the real `asyncio.create_subprocess_exec` path runs: argv, exit
codes, timeouts and stdout parsing are exercised, not mocked away.
"""

import asyncio
import importlib.util
import json
import os
from pathlib import Path
import re
import shlex
import sys
import tempfile
import types
import unittest
from unittest import mock

_UPSTREAM = Path(__file__).resolve().parent.parent / "upstream"
_PLUGIN_DIR = _UPSTREAM / "plugins" / "vitruvian_pagerduty"


class _HTTPForbidden(Exception):
    pass


def _load_plugin_module():
    saved = {name: sys.modules.get(name) for name in list(sys.modules)}

    aiohttp_web = types.ModuleType("aiohttp.web")
    aiohttp_web.HTTPForbidden = _HTTPForbidden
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

        def publish(self, state, part=None):
            self.published.append(state)

    dashhub_api.Plugin = _Plugin
    dashhub_api.field = lambda key, label, **extra: {
        "key": key,
        "label": label,
        **extra,
    }
    sys.modules["dashhub"] = dashhub_pkg
    sys.modules["dashhub.api"] = dashhub_api

    spec = importlib.util.spec_from_file_location(
        "vitruvian_pagerduty_plugin", _PLUGIN_DIR / "plugin.py"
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

SNAPSHOT = {
    "schema": 1,
    "configured": True,
    "stale": False,
    "region": "us",
    "poll_seconds": 60,
    "user": {"id": "PME", "name": "Jamie", "email": "jamie@example.com"},
    "incidents": [
        {
            "id": "PACK1",
            "incident_number": 41,
            "title": "Disk 91% on db-2",
            "status": "acknowledged",
            "urgency": "low",
            "priority": "P3",
            "service": {"id": "PSVC2", "name": "postgres"},
            "html_url": "https://example.pagerduty.com/incidents/PACK1",
            "created_at": "2026-12-09T23:00:00Z",
            "assigned_to_me": False,
        },
        {
            "id": "PTRIG1",
            "incident_number": 42,
            "title": "API 5xx above 2% for checkout",
            "status": "triggered",
            "urgency": "high",
            "priority": "P1",
            "service": {"id": "PSVC1", "name": "checkout-api"},
            "html_url": "https://example.pagerduty.com/incidents/PTRIG1",
            "created_at": "2026-12-09T23:30:00Z",
            "assigned_to_me": True,
        },
        {"id": "PRES1", "title": "Old", "status": "resolved"},
        {"id": "--evil", "title": "Flag-looking id", "status": "triggered"},
    ],
    "oncalls": [
        {
            "schedule_name": "Platform primary",
            "user_name": "Alex Doe",
            "user_id": "PALEX",
            "escalation_policy": "Platform",
            "level": 2,
            "end": "2026-12-10T17:00:00Z",
            "is_me": False,
        },
        {
            "schedule_name": "Platform primary",
            "user_name": "Jamie",
            "user_id": "PME",
            "escalation_policy": "Platform",
            "level": 1,
            "end": "2026-12-10T17:00:00Z",
            "is_me": True,
        },
    ],
    "errors": [],
}


def _req(role="admin", origin=None, host="127.0.0.1:45286", body=None):
    headers = {"Origin": origin} if origin else {}

    async def _json():
        if isinstance(body, Exception):
            raise body
        return body

    data = {"role": role}
    return types.SimpleNamespace(headers=headers, host=host, get=data.get, json=_json)


class FakePdctl:
    """A temporary `pdctl` shell script: it records its argv, one per line,
    then answers per sub-command."""

    def __init__(
        self, tmp, snapshot=None, snapshot_code=0, ack_out=None, ack_code=0, sleep=0
    ):
        self.dir = Path(tmp)
        self.log = self.dir / "calls.log"
        snap = self.dir / "snapshot.json"
        snap.write_text(
            json.dumps(snapshot if snapshot is not None else SNAPSHOT), "utf-8"
        )
        ack = self.dir / "ack.json"
        ack.write_text(ack_out if ack_out is not None else '{"ok": true}', "utf-8")
        self.path = self.dir / "pdctl"
        self.path.write_text(
            "#!/bin/sh\n"
            f"printf '%s\\n' \"$*\" >> {shlex.quote(str(self.log))}\n"
            f"sleep {sleep}\n"
            'case "$1" in\n'
            f"  snapshot) cat {shlex.quote(str(snap))}; exit {snapshot_code} ;;\n"
            f"  action) cat {shlex.quote(str(ack))}; echo 'ack went wrong' >&2; exit {ack_code} ;;\n"
            "esac\n"
            "exit 64\n",
            "utf-8",
        )
        self.path.chmod(0o755)

    def env(self):
        return mock.patch.dict(os.environ, {"PDCTL_BIN": str(self.path)}, clear=False)

    def calls(self):
        if not self.log.exists():
            return []
        return [ln for ln in self.log.read_text("utf-8").splitlines() if ln]


def _plugin():
    plugin = MOD.VitruvianPagerDuty(host=None, folder=_PLUGIN_DIR)
    asyncio.run(plugin.start())
    return plugin


class LocatePdctlTest(unittest.TestCase):
    def test_pdctl_bin_wins_then_home_local_bin(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp) / "home"
            local = home / ".local" / "bin" / "pdctl"
            local.parent.mkdir(parents=True)
            local.write_text("#!/bin/sh\n", "utf-8")
            local.chmod(0o755)
            env_bin = Path(tmp) / "custom-pdctl"
            env_bin.write_text("#!/bin/sh\n", "utf-8")
            env_bin.chmod(0o755)
            with mock.patch.dict(os.environ, {"PDCTL_BIN": str(env_bin)}):
                self.assertEqual(MOD.pdctl_binary(home=home), str(env_bin))
            with mock.patch.dict(os.environ, {"PDCTL_BIN": ""}):
                self.assertEqual(MOD.pdctl_binary(home=home), str(local))

    def test_non_executable_is_skipped_and_path_is_last(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp) / "home"
            local = home / ".local" / "bin" / "pdctl"
            local.parent.mkdir(parents=True)
            local.write_text("not executable", "utf-8")
            local.chmod(0o644)
            with (
                mock.patch.dict(os.environ, {"PDCTL_BIN": ""}),
                mock.patch.object(
                    MOD.Path, "is_file", lambda self: str(self) == str(local)
                ),
                mock.patch.object(
                    MOD.shutil, "which", return_value="/somewhere/pdctl"
                ) as which,
            ):
                self.assertEqual(MOD.pdctl_binary(home=home), "/somewhere/pdctl")
                which.assert_called_once_with("pdctl")


class ParseTest(unittest.TestCase):
    def test_snapshot_keeps_active_incidents_triggered_first(self):
        state = MOD.normalize_snapshot(SNAPSHOT, now=1000)
        self.assertIsNone(state["error"])
        self.assertEqual([i["id"] for i in state["incidents"]], ["PTRIG1", "PACK1"])
        self.assertEqual(state["counts"], {"triggered": 1, "acknowledged": 1})
        top = state["incidents"][0]
        self.assertEqual(top["service"], "checkout-api")
        self.assertEqual(top["number"], "42")
        self.assertEqual(top["priority"], "P1")
        self.assertTrue(top["assigned_to_me"])
        self.assertTrue(state["me_on_call"])
        self.assertEqual(state["oncall"][0]["user"], "Jamie")
        self.assertEqual(state["oncall"][0]["level"], 1)
        self.assertEqual(state["fetched_at"], 1000)

    def test_unconfigured_snapshot_says_how_to_set_up(self):
        raw = {
            "configured": False,
            "incidents": [],
            "oncalls": [],
            "errors": ["PagerDuty is not set up: run `pdctl setup`"],
            "setup_command": "pdctl setup",
        }
        state = MOD.normalize_snapshot(raw)
        self.assertEqual(state["error"], "unconfigured")
        self.assertEqual(state["setup_command"], "pdctl setup")
        self.assertEqual(state["warnings"], [])

    def test_lenient_on_strings_and_unknown_keys(self):
        raw = {
            "incidents": [
                {
                    "id": "P1X",
                    "summary": "Down",
                    "status": "ACKED",
                    "service": "web",
                    "priority": {"name": "P2"},
                    "new_key": 1,
                },
                "garbage",
                {"status": "triggered"},
            ],
            "oncall": [{"user": "Sam", "schedule": "S"}, {"schedule": "no user"}],
        }
        state = MOD.normalize_snapshot(raw)
        self.assertEqual(len(state["incidents"]), 1)
        self.assertEqual(state["incidents"][0]["status"], "acknowledged")
        self.assertEqual(state["incidents"][0]["title"], "Down")
        self.assertEqual(state["incidents"][0]["priority"], "P2")
        self.assertEqual([o["user"] for o in state["oncall"]], ["Sam"])

    def test_non_https_link_dropped(self):
        raw = {
            "incidents": [
                {"id": "PX", "status": "triggered", "html_url": "javascript:alert(1)"}
            ]
        }
        self.assertIsNone(MOD.normalize_snapshot(raw)["incidents"][0]["html_url"])

    def test_valid_incident_id(self):
        for good in ("PABC123", "Q1-2_3", "a" * 64):
            self.assertTrue(MOD.valid_incident_id(good), good)
        for bad in ("", "-rf", "--confirm", "a b", "P1;ls", "a" * 65, None, 42, "Ünï"):
            self.assertFalse(MOD.valid_incident_id(bad), bad)

    def test_tidy_and_words_of(self):
        self.assertEqual(MOD.tidy("\n  first line\x07\nsecond"), "first line")
        self.assertTrue(MOD.tidy("x" * 500).endswith("..."))
        self.assertEqual(
            MOD.words_of('{"error": {"message": "token expired"}}'), "token expired"
        )
        self.assertIsNone(MOD.words_of("not json"))


class PollTest(unittest.TestCase):
    def test_poll_runs_snapshot_json_and_publishes_once_per_change(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(tmp)
            plugin = _plugin()
            with fake.env():
                asyncio.run(plugin.poll())
                asyncio.run(plugin.poll())
            self.assertEqual(fake.calls(), ["snapshot --json", "snapshot --json"])
            self.assertEqual(len(plugin.published), 1)
            self.assertEqual(plugin.published[0]["counts"]["triggered"], 1)

    def test_missing_pdctl_publishes_missing_state(self):
        plugin = _plugin()
        with mock.patch.object(MOD, "pdctl_binary", return_value=None):
            asyncio.run(plugin.poll())
        state = plugin.published[-1]
        self.assertEqual(state["error"], "missing")
        self.assertFalse(state["available"])
        self.assertEqual(state["incidents"], [])

    def test_vanished_binary_is_missing_not_a_crash(self):
        plugin = _plugin()
        with (
            mock.patch.dict(os.environ, {"PDCTL_BIN": ""}),
            mock.patch.object(MOD, "pdctl_binary", return_value="/nonexistent/pdctl"),
        ):
            asyncio.run(plugin.poll())
        self.assertEqual(plugin.published[-1]["error"], "missing")

    def test_failure_exit_and_bad_json_become_failed_state(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(
                tmp, snapshot={"error": "PagerDuty said 401"}, snapshot_code=3
            )
            plugin = _plugin()
            with fake.env():
                asyncio.run(plugin.poll())
            self.assertEqual(plugin.published[-1]["error"], "failed")
            self.assertEqual(plugin.published[-1]["message"], "PagerDuty said 401")
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(tmp)
            (Path(tmp) / "snapshot.json").write_text("{not json", "utf-8")
            plugin = _plugin()
            with fake.env():
                asyncio.run(plugin.poll())
            self.assertEqual(plugin.published[-1]["error"], "failed")

    def test_timeout_kills_pdctl_and_reports_failed(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(tmp, sleep=5)
            plugin = _plugin()
            with fake.env(), mock.patch.object(MOD, "READ_TIMEOUT", 0.3):
                asyncio.run(plugin.poll())
            self.assertEqual(plugin.published[-1]["error"], "failed")
            self.assertIn("too long", plugin.published[-1]["message"])


class RoutesTest(unittest.TestCase):
    def test_refresh_passes_refresh_flag(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(tmp)
            plugin = _plugin()
            with fake.env():
                res = asyncio.run(plugin.refresh_route(_req("control")))
            self.assertEqual(res["data"], {"ok": True})
            self.assertEqual(fake.calls(), ["snapshot --json --refresh"])

    def test_ack_runs_exact_pdctl_action_then_refreshes(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(tmp)
            plugin = _plugin()
            with fake.env():
                res = asyncio.run(
                    plugin.ack_route(
                        _req(
                            "admin",
                            origin="http://127.0.0.1:45286",
                            body={"id": "PTRIG1"},
                        )
                    )
                )
            self.assertEqual(res["status"], 200)
            self.assertEqual(res["data"], {"ok": True, "id": "PTRIG1"})
            self.assertEqual(
                fake.calls(), ["action ack PTRIG1 --json", "snapshot --json --refresh"]
            )
            self.assertTrue(plugin.published)

    def test_ack_rejects_flag_like_or_missing_ids_without_running(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(tmp)
            plugin = _plugin()
            with fake.env():
                for body in (
                    {"id": "--confirm"},
                    {"id": "P1; rm -rf ~"},
                    {},
                    ["PTRIG1"],
                    ValueError("bad json"),
                ):
                    res = asyncio.run(plugin.ack_route(_req("control", body=body)))
                    self.assertEqual(res["status"], 400, body)
            self.assertEqual(fake.calls(), [])

    def test_ack_failure_exit_and_ok_false_are_reported(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(
                tmp, ack_out='{"error": "Incident already resolved"}', ack_code=1
            )
            plugin = _plugin()
            with fake.env():
                res = asyncio.run(
                    plugin.ack_route(_req("control", body={"id": "PTRIG1"}))
                )
            self.assertEqual(res["status"], 502)
            self.assertEqual(res["data"]["message"], "Incident already resolved")
            self.assertEqual(fake.calls(), ["action ack PTRIG1 --json"])
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(
                tmp, ack_out='{"ok": false, "message": "no permission"}', ack_code=0
            )
            plugin = _plugin()
            with fake.env():
                res = asyncio.run(
                    plugin.ack_route(_req("control", body={"id": "PTRIG1"}))
                )
            self.assertEqual(res["status"], 502)
            self.assertEqual(res["data"]["message"], "no permission")

    def test_ack_with_missing_pdctl_is_502_not_a_crash(self):
        plugin = _plugin()
        with mock.patch.object(MOD, "pdctl_binary", return_value=None):
            res = asyncio.run(plugin.ack_route(_req("control", body={"id": "PTRIG1"})))
        self.assertEqual(res["status"], 502)
        self.assertEqual(res["data"]["error"], "missing")

    def test_routes_refuse_view_missing_role_and_foreign_origin(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = FakePdctl(tmp)
            plugin = _plugin()
            with fake.env():
                for route in (plugin.refresh_route, plugin.ack_route):
                    for req in (
                        _req("view", body={"id": "PTRIG1"}),
                        _req(None, body={"id": "PTRIG1"}),
                        _req("none", body={"id": "PTRIG1"}),
                        _req(
                            "admin", origin="http://evil.example", body={"id": "PTRIG1"}
                        ),
                        _req(
                            "admin",
                            origin="https://127.0.0.1:45286",
                            body={"id": "PTRIG1"},
                        ),
                    ):
                        with self.assertRaises(_HTTPForbidden):
                            asyncio.run(route(req))
            self.assertEqual(fake.calls(), [])

    def test_routes_are_post_only(self):
        self.assertEqual(
            {(m, n) for m, n, _ in _plugin().routes()},
            {("POST", "refresh"), ("POST", "ack")},
        )


class RedactTest(unittest.TestCase):
    def test_view_screens_see_counts_not_details(self):
        plugin = _plugin()
        state = MOD.normalize_snapshot(SNAPSHOT)
        state["warnings"] = ["mcp: jamie@example.com token expired"]
        red = plugin.redact("vitruvian_pagerduty", state)
        self.assertTrue(red["redacted"])
        self.assertEqual(red["counts"], state["counts"])
        self.assertEqual(red["me_on_call"], True)
        self.assertEqual(red["oncall"], [])
        self.assertEqual(red["warnings"], [])
        dumped = json.dumps(red)
        for secret in (
            "API 5xx",
            "checkout-api",
            "postgres",
            "PTRIG1",
            "Alex Doe",
            "jamie@example.com",
            "pagerduty.com",
            "Platform",
        ):
            self.assertNotIn(secret, dumped)
        self.assertEqual(
            [i["status"] for i in red["incidents"]], ["triggered", "acknowledged"]
        )
        # The original is untouched for control/admin screens.
        self.assertEqual(
            state["incidents"][0]["title"], "API 5xx above 2% for checkout"
        )

    def test_redact_hides_failure_text(self):
        plugin = _plugin()
        red = plugin.redact(
            "vitruvian_pagerduty",
            MOD.failure_state("failed", "401 for jamie@example.com"),
        )
        self.assertIsNone(red["message"])
        self.assertEqual(red["error"], "failed")

    def test_other_keys_pass_through(self):
        self.assertEqual(_plugin().redact("other", {"a": 1}), {"a": 1})


class ShapeTest(unittest.TestCase):
    def test_plugin_metadata(self):
        cls = MOD.VitruvianPagerDuty
        self.assertEqual(cls.id, "vitruvian_pagerduty")
        self.assertTrue(cls.opt_in)
        self.assertEqual(cls.category, "agents")
        self.assertEqual(cls.widgets[0]["type"], "vitruvian_pagerduty.incidents")

    def test_no_shell_execution(self):
        source = (_PLUGIN_DIR / "plugin.py").read_text("utf-8")
        self.assertNotIn("shell=True", source)
        self.assertNotIn("create_subprocess_shell", source)
        self.assertNotIn("os.system", source)
        self.assertIn("create_subprocess_exec", source)

    def test_translation_keys_exist_in_en_and_fr(self):
        widget = (_PLUGIN_DIR / "widget.js").read_text("utf-8")
        plugin_py = (_PLUGIN_DIR / "plugin.py").read_text("utf-8")
        en = json.loads((_PLUGIN_DIR / "locales" / "en.json").read_text("utf-8"))
        fr = json.loads((_PLUGIN_DIR / "locales" / "fr.json").read_text("utf-8"))
        keys = set(
            re.findall(
                r'"(vitruvian_pagerduty\.[a-z0-9_]+)"', widget + "\n" + plugin_py
            )
        ) - {
            "vitruvian_pagerduty.incidents",
        }
        self.assertTrue(keys)
        for key in keys:
            self.assertIn(key, en, f"missing {key} in en.json")
            self.assertIn(key, fr, f"missing {key} in fr.json")
        self.assertEqual(set(en), set(fr))

    def test_license_headers(self):
        for name in ("plugin.py", "widget.js", "widget.css"):
            head = (_PLUGIN_DIR / name).read_text("utf-8")[:400]
            self.assertIn("Copyright (c) 2026 VitruvianSoftware", head, name)


if __name__ == "__main__":
    unittest.main()
