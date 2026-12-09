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

"""Unit tests for Vitruvian Hub's standalone vitruvian_telemetry plugin."""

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
_PLUGIN_DIR = _UPSTREAM / "plugins" / "vitruvian_telemetry"


def _load_plugin_module():
    saved = {name: sys.modules.get(name) for name in list(sys.modules)}

    class _HTTPForbidden(Exception):
        pass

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

        def publish(self, state, part=None):
            pass

    dashhub_api.Plugin = _Plugin
    dashhub_api.field = lambda key, label, **extra: {
        "key": key,
        "label": label,
        **extra,
    }
    sys.modules["dashhub"] = dashhub_pkg
    sys.modules["dashhub.api"] = dashhub_api

    spec = importlib.util.spec_from_file_location(
        "vitruvian_telemetry_plugin", _PLUGIN_DIR / "plugin.py"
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


class TestVitruvianTelemetryPlugin(unittest.TestCase):
    def test_helper_discovery_from_dashhub_bundle(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            upstream = root / "upstream"
            upstream.mkdir()
            helper = root / "bin" / "vitruvian-telemetry"
            helper.parent.mkdir()
            helper.write_text("#!/bin/sh\nexit 0\n", "utf-8")
            helper.chmod(0o755)
            with mock.patch.dict(
                os.environ,
                {"DASHHUB_BUNDLE": str(upstream), "VITRUVIAN_TELEMETRY_BIN": ""},
                clear=False,
            ):
                self.assertEqual(MOD.helper_binary(), str(helper))

    def test_read_snapshot_file_and_normalize(self):
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "agent-telemetry.json"
            payload = {
                "version": 1,
                "updatedAt": "2026-12-08T15:50:00Z",
                "source": "atrium",
                "providers": [
                    {
                        "id": "claude",
                        "displayName": "Claude",
                        "account": "james@example.com",
                        "plan": "Max",
                        "windows": [
                            {
                                "id": "claude.sd",
                                "label": "Weekly · all models",
                                "shortLabel": "Claude 7 d",
                                "kind": "weekly",
                                "usedPercent": 50,
                                "resetsAt": "2026-12-10T06:00:00Z",
                            }
                        ],
                    }
                ],
                "spending": {
                    "todayUsd": 154,
                    "thirtyDayUsd": 3991,
                    "todayTokens": 2400000,
                    "thirtyDayTokens": 14000000000,
                },
            }
            file.write_text(json.dumps(payload), "utf-8")
            with mock.patch.dict(
                os.environ, {"VITRUVIAN_AGENT_TELEMETRY_FILE": str(file)}, clear=False
            ):
                loaded = MOD.read_snapshot_file(
                    max_age=300, now=MOD._epoch("2026-12-08T15:51:00Z")
                )
            norm = MOD.normalize_snapshot(loaded)
            self.assertEqual(norm["source"], "atrium")
            self.assertEqual(norm["providers"][0]["windows"][0]["remainingPercent"], 50)
            self.assertEqual(norm["providers"][0]["windows"][0]["usedPercent"], 50)

    def test_redact_strips_account_and_refresh_checks_origin(self):
        plugin = MOD.VitruvianTelemetry(host=None, folder=_PLUGIN_DIR)
        asyncio.run(plugin.start())
        state = {
            "updated_at": 1796745000,
            "source": "atrium",
            "providers": [
                {
                    "id": "claude",
                    "displayName": "Claude",
                    "account": "james@example.com",
                    "windows": [],
                }
            ],
        }
        redacted = plugin.redact("vitruvian_telemetry", state)
        self.assertNotIn("account", redacted["providers"][0])
        self.assertEqual(state["providers"][0]["account"], "james@example.com")

        bad_origin_req = types.SimpleNamespace(
            headers={"Origin": "http://evil.example"},
            host="127.0.0.1:45286",
            get=lambda _k: "admin",
        )
        with self.assertRaises(Exception):
            asyncio.run(plugin.refresh_route(bad_origin_req))

        view_req = types.SimpleNamespace(
            headers={},
            host="127.0.0.1:45286",
            get=lambda k: "view" if k == "role" else None,
        )
        with self.assertRaises(Exception):
            asyncio.run(plugin.refresh_route(view_req))

    def test_translation_keys_exist_in_en_and_fr(self):
        widget = (_PLUGIN_DIR / "widget.js").read_text("utf-8")
        plugin_py = (_PLUGIN_DIR / "plugin.py").read_text("utf-8")
        en = json.loads((_PLUGIN_DIR / "locales" / "en.json").read_text("utf-8"))
        fr = json.loads((_PLUGIN_DIR / "locales" / "fr.json").read_text("utf-8"))
        keys = set(
            re.findall(
                r'"(vitruvian_telemetry\.[a-z0-9_]+)"', widget + "\n" + plugin_py
            )
        ) - {
            "vitruvian_telemetry.usage",
        }
        self.assertTrue(keys)
        for key in keys:
            self.assertIn(key, en, f"missing {key} in en.json")
            self.assertIn(key, fr, f"missing {key} in fr.json")

    def test_plugin_groups_under_agents_category(self):
        self.assertEqual(MOD.VitruvianTelemetry.category, "agents")


if __name__ == "__main__":
    unittest.main()
