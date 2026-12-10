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


"""Unit tests for Vitruvian Hub's vitruvian_dev_focus plugin (stdlib only)."""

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
_PLUGIN_DIR = _UPSTREAM / "plugins" / "vitruvian_dev_focus"


class _HTTPForbidden(Exception):
    pass


class _HTTPBadRequest(Exception):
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
    aiohttp_mod.ClientTimeout = lambda **kw: kw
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

        @property
        def http(self):
            return self.host.http

        def t(self, text, **values):
            return text

        def publish(self, state, part=None):
            self.published.append(state)

    def _action(id, label, fields=(), **extra):
        def wrap(fn):
            fn._dh = {
                "kind": "action",
                "id": id,
                "label": label,
                "fields": list(fields),
                **extra,
            }
            return fn

        return wrap

    dashhub_api.Plugin = _Plugin
    dashhub_api.action = _action
    dashhub_api.field = lambda key, label, **extra: {
        "key": key,
        "label": label,
        **extra,
    }
    sys.modules["dashhub"] = dashhub_pkg
    sys.modules["dashhub.api"] = dashhub_api

    spec = importlib.util.spec_from_file_location(
        "vitruvian_dev_focus_plugin", _PLUGIN_DIR / "plugin.py"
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


class _Resp:
    def __init__(self, status, body):
        self.status = status
        self._body = body

    async def __aenter__(self):
        return self

    async def __aexit__(self, *exc):
        return False

    async def json(self, content_type=None):
        return self._body


class FakeHTTP:
    """Answers GET/POST by URL path; records every call (url, json, headers)."""

    def __init__(self, routes=None, fail=False):
        self.routes = routes or {}
        self.fail = fail
        self.calls = []

    def _answer(self, method, url, body, headers):
        self.calls.append((method, url, body, headers or {}))
        if self.fail:
            raise OSError("connection refused")
        path = "/" + url.split("/", 3)[3]
        status, payload = self.routes.get((method, path), (404, None))
        return _Resp(status, payload)

    def get(self, url, headers=None, timeout=None):
        return self._answer("GET", url, None, headers)

    def post(self, url, json=None, headers=None, timeout=None):
        return self._answer("POST", url, json, headers)


def courier_envelope(chats):
    return {
        "jsonrpc": "2.0",
        "id": 1,
        "result": {"content": [{"type": "text", "text": json.dumps({"chats": chats})}]},
    }


PHONE = {
    "connected": True,
    "device": {"id": "p1", "name": "James's Pixel", "model": "Pixel 9"},
    "battery": {"percent": 14, "charging": False},
    "call_state": {"state": "ringing", "name": "Alice Smith", "number": "+15550100"},
}
INHIBIT = {"active": True, "reasons": ["hub"], "expires_at": None}
ALERTS = {"enabled": True, "threshold_percent": 20, "triggered": False}
HOST = {"hostname": "james-mbp", "agent_version": "0.1.78"}
CHATS = [
    {
        "id": "c1",
        "title": "Design team",
        "network": "slack",
        "unreadCount": 3,
        "lastActivity": "2026-12-09T10:00:00Z",
        "preview": "Can you review the mock?",
    },
    {
        "id": "c2",
        "title": "Mom",
        "network": "imessage",
        "unreadCount": 1,
        "lastActivity": "2026-12-09T11:00:00Z",
        "preview": "Call me",
    },
    {
        "id": "c3",
        "title": "Muted",
        "network": "slack",
        "unreadCount": 9,
        "isMuted": True,
    },
    {"id": "c4", "title": "Read", "network": "slack", "unreadCount": 0},
]


def full_routes():
    return {
        ("POST", "/v0/mcp"): (200, courier_envelope(CHATS)),
        ("GET", "/v1/phone"): (200, PHONE),
        ("GET", "/v1/inhibit"): (200, INHIBIT),
        ("GET", "/v1/alerts/battery"): (200, ALERTS),
        ("GET", "/v1/host"): (200, HOST),
        ("POST", "/v1/inhibit"): (200, {"active": False}),
        ("POST", "/v1/phone/call-action"): (200, {"ok": True, "action": "mute_ringer"}),
    }


def req(role="control", origin=None, host="127.0.0.1:45286", body=None):
    headers = {"Origin": origin} if origin else {}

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


class DevFocusCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        tooldata = self.root / "ToolData"
        (tooldata / "dev.vitruvian.remote" / "config").mkdir(parents=True)
        (tooldata / "dev.vitruvian.remote" / "config" / "token").write_text(
            "remote-tok\n"
        )
        (tooldata / "dev.vitruvian.courier").mkdir(parents=True)
        (tooldata / "dev.vitruvian.courier" / "token").write_text("courier-tok\n")
        (tooldata / "dev.vitruvian.speaker").mkdir(parents=True)
        self.settings = tooldata / "dev.vitruvian.speaker" / "settings.json"
        self.settings.write_text(
            json.dumps({"enabled": True, "ai_voice": "Kore", "targets": {"a": 1}})
        )
        os.chmod(self.settings, 0o600)
        self.hub_data = tooldata / "dev.vitruvian.hub" / "dashhub"
        self.hub_data.mkdir(parents=True)
        self.env = mock.patch.dict(
            os.environ,
            {
                "VITRUVIAN_HUB_TOOLDATA": "",
                "VITRUVIAN_HUB_REMOTE_TOKEN_FILE": "",
                "VITRUVIAN_HUB_COURIER_TOKEN_FILE": "",
                "VITRUVIAN_HUB_SPEAKER_SETTINGS": "",
            },
        )
        self.env.start()
        self.http = FakeHTTP(full_routes())
        self.plugin = self.make(self.http)

    def tearDown(self):
        self.env.stop()
        self.tmp.cleanup()

    def make(self, http):
        host = types.SimpleNamespace(data=self.hub_data, http=http)
        plugin = MOD.VitruvianDevFocus(host=host, folder=_PLUGIN_DIR)
        asyncio.run(plugin.start())
        return plugin


class TestAggregation(DevFocusCase):
    def test_snapshot_aggregates_courier_remote_and_speaker(self):
        state = asyncio.run(self.plugin.snapshot())
        courier = state["courier"]
        self.assertTrue(courier["available"])
        self.assertEqual(courier["unread"], 4)  # muted and read chats are left out
        self.assertEqual(courier["chats"], 2)
        self.assertEqual(
            [c["id"] for c in courier["top"]], ["c2", "c1"]
        )  # newest first
        phone = state["remote"]["phone"]
        self.assertEqual(phone["battery"], 14)
        self.assertFalse(phone["charging"])
        self.assertTrue(phone["low"])  # 14% <= 20% threshold
        self.assertTrue(phone["in_call"])
        self.assertEqual(phone["caller"], "Alice Smith")
        self.assertTrue(state["remote"]["inhibit"]["active"])
        self.assertEqual(state["remote"]["host"], "james-mbp")
        self.assertEqual(state["speaker"], {"available": True, "enabled": True})
        self.assertTrue(state["keep_awake"])
        self.assertTrue(state["speaker_on"])

    def test_tokens_come_from_tooldata_and_go_only_to_loopback(self):
        asyncio.run(self.plugin.snapshot())
        mcp = [c for c in self.http.calls if c[1].endswith("/v0/mcp")][0]
        self.assertEqual(mcp[1], "http://127.0.0.1:23390/v0/mcp")
        self.assertEqual(mcp[3]["Authorization"], "Bearer courier-tok")
        self.assertEqual(mcp[2]["params"]["name"], "search_chats")
        phone = [c for c in self.http.calls if c[1].endswith("/v1/phone")][0]
        self.assertEqual(phone[3]["Authorization"], "Bearer remote-tok")
        for _, url, _, _ in self.http.calls:
            self.assertTrue(url.startswith("http://127.0.0.1:"), url)

    def test_non_loopback_urls_are_refused(self):
        self.plugin.config = {
            "courier_url": "http://evil.example:23390",
            "remote_url": "https://127.0.0.1:7411",
        }
        state = asyncio.run(self.plugin.snapshot())
        self.assertEqual(
            state["courier"], {"available": False, "reason": "not_loopback"}
        )
        self.assertEqual(
            state["remote"], {"available": False, "reason": "not_loopback"}
        )
        self.assertEqual(self.http.calls, [])
        self.assertIsNone(MOD.loopback_url("http://10.0.0.5:7411"))
        self.assertEqual(
            MOD.loopback_url("http://localhost:7411/"), "http://localhost:7411"
        )

    def test_courier_port_file_is_used_when_no_url_is_set(self):
        (self.root / "ToolData" / "dev.vitruvian.courier" / "port").write_text("23999")
        self.plugin.config = {"courier_url": ""}
        self.assertEqual(self.plugin._courier_url(), "http://127.0.0.1:23999")

    def test_missing_services_fall_back_gracefully(self):
        (self.root / "ToolData" / "dev.vitruvian.courier" / "token").unlink()
        self.settings.unlink()
        plugin = self.make(FakeHTTP(fail=True))
        with mock.patch.object(MOD, "HOME_REMOTE_TOKEN", str(self.root / "nope")):
            state = asyncio.run(plugin.snapshot())
        self.assertEqual(state["courier"], {"available": False, "reason": "no_token"})
        self.assertEqual(state["remote"], {"available": False, "reason": "offline"})
        self.assertEqual(
            state["speaker"], {"available": False, "reason": "not_installed"}
        )
        self.assertFalse(state["keep_awake"])
        self.assertFalse(state["speaker_on"])

    def test_courier_token_refused_and_offline(self):
        routes = full_routes()
        routes[("POST", "/v0/mcp")] = (401, None)
        state = asyncio.run(self.make(FakeHTTP(routes)).snapshot())
        self.assertEqual(state["courier"]["reason"], "token_refused")
        routes[("POST", "/v0/mcp")] = (
            200,
            {"result": {"isError": True, "content": []}},
        )
        state = asyncio.run(self.make(FakeHTTP(routes)).snapshot())
        self.assertEqual(state["courier"]["reason"], "offline")

    def test_poll_publishes_only_on_change(self):
        asyncio.run(self.plugin.poll())
        asyncio.run(self.plugin.poll())
        self.assertEqual(len(self.plugin.published), 1)


class TestSpeakerWrite(DevFocusCase):
    def test_atomic_write_flips_enabled_and_keeps_other_keys(self):
        MOD.write_speaker_enabled(self.settings, False)
        data = json.loads(self.settings.read_text())
        self.assertEqual(
            data, {"enabled": False, "ai_voice": "Kore", "targets": {"a": 1}}
        )
        self.assertEqual(os.stat(self.settings).st_mode & 0o777, 0o600)
        leftovers = [
            p.name for p in self.settings.parent.iterdir() if p.name.endswith(".tmp")
        ]
        self.assertEqual(leftovers, [])
        self.assertTrue(self.settings.with_name("settings.json.lock").exists())
        self.assertFalse(MOD.read_speaker_enabled(self.settings))

    def test_write_refuses_missing_file_bad_json_and_non_bool(self):
        with self.assertRaises(FileNotFoundError):
            MOD.write_speaker_enabled(self.settings.with_name("absent.json"), True)
        self.assertFalse(self.settings.with_name("absent.json").exists())
        with self.assertRaises(ValueError):
            MOD.write_speaker_enabled(self.settings, "yes")
        self.settings.write_text("[1, 2]")
        with self.assertRaises(ValueError):
            MOD.write_speaker_enabled(self.settings, True)
        self.assertEqual(self.settings.read_text(), "[1, 2]")  # untouched on failure

    def test_failed_write_leaves_original_and_no_temp_file(self):
        before = self.settings.read_text()
        with mock.patch.object(MOD.os, "replace", side_effect=OSError("disk full")):
            with self.assertRaises(OSError):
                MOD.write_speaker_enabled(self.settings, False)
        self.assertEqual(self.settings.read_text(), before)
        self.assertEqual(
            [p for p in self.settings.parent.iterdir() if p.name.endswith(".tmp")], []
        )


class TestActionsAndRoutes(DevFocusCase):
    def posts(self, path):
        return [c for c in self.http.calls if c[0] == "POST" and c[1].endswith(path)]

    def test_keep_awake_action_toggles_from_current_state(self):
        asyncio.run(self.plugin.poll())  # keep_awake is True
        asyncio.run(self.plugin.keep_awake())
        sent = self.posts("/v1/inhibit")[-1]
        self.assertEqual(sent[2], {"enabled": False})
        self.assertEqual(sent[3]["Authorization"], "Bearer remote-tok")
        asyncio.run(self.plugin.keep_awake(mode="on"))
        self.assertEqual(self.posts("/v1/inhibit")[-1][2]["enabled"], True)

    def test_speaker_action_writes_settings(self):
        asyncio.run(self.plugin.poll())
        asyncio.run(self.plugin.speaker())
        self.assertFalse(json.loads(self.settings.read_text())["enabled"])
        asyncio.run(self.plugin.speaker(mode="on"))
        self.assertTrue(json.loads(self.settings.read_text())["enabled"])

    def test_silence_call_posts_mute_ringer(self):
        asyncio.run(self.plugin.silence_call())
        self.assertEqual(
            self.posts("/v1/phone/call-action")[-1][2], {"action": "mute_ringer"}
        )

    def test_deep_focus_and_desk_ready_presets(self):
        asyncio.run(self.plugin.poll())  # phone is ringing
        result = asyncio.run(self.plugin.deep_focus())
        self.assertEqual(result["errors"], [])
        self.assertEqual(self.posts("/v1/inhibit")[-1][2]["enabled"], True)
        self.assertFalse(json.loads(self.settings.read_text())["enabled"])
        self.assertEqual(len(self.posts("/v1/phone/call-action")), 1)
        result = asyncio.run(self.plugin.desk_ready())
        self.assertEqual(result["errors"], [])
        self.assertEqual(self.posts("/v1/inhibit")[-1][2], {"enabled": False})
        self.assertTrue(json.loads(self.settings.read_text())["enabled"])
        self.assertEqual(
            len(self.posts("/v1/phone/call-action")), 1
        )  # Desk Ready never silences

    def test_preset_reports_each_failure(self):
        self.settings.unlink()
        routes = full_routes()
        routes[("POST", "/v1/inhibit")] = (403, None)
        plugin = self.make(FakeHTTP(routes))
        result = asyncio.run(plugin.desk_ready())
        self.assertEqual(len(result["errors"]), 2)

    def test_remote_actions_need_a_token(self):
        (self.root / "ToolData" / "dev.vitruvian.remote" / "config" / "token").unlink()
        with mock.patch.object(MOD, "HOME_REMOTE_TOKEN", str(self.root / "nope")):
            with self.assertRaises(RuntimeError):
                asyncio.run(self.plugin.set_keep_awake(True))
        self.assertEqual(self.posts("/v1/inhibit"), [])

    def test_actions_are_declared_for_the_widget(self):
        declared = {
            fn._dh["id"]
            for fn in vars(MOD.VitruvianDevFocus).values()
            if hasattr(fn, "_dh")
        }
        self.assertEqual(
            declared,
            {"keep_awake", "speaker", "silence_call", "deep_focus", "desk_ready"},
        )
        may = MOD.VitruvianDevFocus.widgets[0]["may"]
        self.assertEqual(set(may), {f"vitruvian_dev_focus.{a}" for a in declared})

    def test_every_post_route_checks_role(self):
        routes = self.plugin.routes()
        self.assertTrue(all(method == "POST" for method, _, _ in routes))
        bodies = {
            "inhibit": {"enabled": True},
            "speaker": {"enabled": False},
            "call": {"action": "silence"},
            "preset": {"name": "deep_focus"},
            "refresh": {},
        }
        for _, name, handler in routes:
            for role in ("view", "none", None):
                with self.assertRaises(_HTTPForbidden, msg=f"{name} as {role}"):
                    asyncio.run(handler(req(role=role, body=bodies[name])))
        self.assertEqual(self.posts("/v1/inhibit"), [])
        self.assertTrue(json.loads(self.settings.read_text())["enabled"])

    def test_every_post_route_checks_origin(self):
        bodies = {
            "inhibit": {"enabled": True},
            "speaker": {"enabled": False},
            "call": {"action": "silence"},
            "preset": {"name": "deep_focus"},
            "refresh": {},
        }
        for _, name, handler in self.plugin.routes():
            with self.assertRaises(_HTTPForbidden, msg=name):
                asyncio.run(
                    handler(
                        req(
                            role="admin",
                            origin="http://evil.example",
                            body=bodies[name],
                        )
                    )
                )
        self.assertEqual(self.posts("/v1/inhibit"), [])
        self.assertTrue(json.loads(self.settings.read_text())["enabled"])

    def test_routes_work_for_control_and_admin_with_same_origin(self):
        r = asyncio.run(
            self.plugin.inhibit_route(
                req(
                    role="control",
                    origin="http://127.0.0.1:45286",
                    body={"enabled": True},
                )
            )
        )
        self.assertEqual(r, {"status": 200, "data": {"ok": True}})
        r = asyncio.run(
            self.plugin.speaker_route(req(role="admin", body={"enabled": False}))
        )
        self.assertEqual(r["data"], {"ok": True})
        self.assertFalse(json.loads(self.settings.read_text())["enabled"])
        r = asyncio.run(self.plugin.call_route(req(body={"action": "silence"})))
        self.assertEqual(r["data"], {"ok": True})
        r = asyncio.run(self.plugin.preset_route(req(body={"name": "desk_ready"})))
        self.assertEqual(r["data"]["ok"], True)

    def test_routes_reject_bad_bodies(self):
        with self.assertRaises(_HTTPBadRequest):
            asyncio.run(self.plugin.inhibit_route(req(body={"enabled": "yes"})))
        with self.assertRaises(_HTTPBadRequest):
            asyncio.run(self.plugin.speaker_route(req(body=ValueError("not json"))))
        with self.assertRaises(_HTTPBadRequest):
            asyncio.run(self.plugin.preset_route(req(body={"name": "rm -rf"})))
        with self.assertRaises(_HTTPBadRequest):
            asyncio.run(self.plugin.call_route(req(body={"action": "dial"})))

    def test_route_failure_is_reported_not_raised(self):
        self.settings.unlink()
        r = asyncio.run(self.plugin.speaker_route(req(body={"enabled": True})))
        self.assertEqual(r["status"], 502)
        self.assertFalse(r["data"]["ok"])


class TestRedact(DevFocusCase):
    def test_redact_hides_previews_callers_and_names(self):
        state = asyncio.run(self.plugin.snapshot())
        red = self.plugin.redact("vitruvian_dev_focus", state)
        self.assertEqual(red["courier"]["unread"], 4)
        self.assertEqual(red["courier"]["top"], [{"unread": 1}, {"unread": 3}])
        phone = red["remote"]["phone"]
        self.assertEqual(
            (phone["name"], phone["caller"], phone["number"]), ("", "", "")
        )
        self.assertEqual(phone["battery"], 14)
        self.assertEqual(red["remote"]["host"], "")
        self.assertTrue(red["keep_awake"])
        blob = json.dumps(red)
        for secret in (
            "Design team",
            "Call me",
            "Alice",
            "+1555",
            "Pixel",
            "james-mbp",
        ):
            self.assertNotIn(secret, blob)
        # The original is not changed, and other keys pass through.
        self.assertEqual(state["remote"]["phone"]["caller"], "Alice Smith")
        self.assertEqual(self.plugin.redact("other", {"x": 1}), {"x": 1})

    def test_redact_handles_offline_state(self):
        offline = {
            "courier": {"available": False, "reason": "offline"},
            "remote": {"available": False, "reason": "offline"},
        }
        red = self.plugin.redact("vitruvian_dev_focus", offline)
        self.assertEqual(red["courier"]["top"], [])
        self.assertEqual(red["remote"]["host"], "")


class TestStaticContract(unittest.TestCase):
    def test_plugin_metadata(self):
        cls = MOD.VitruvianDevFocus
        self.assertEqual(cls.id, "vitruvian_dev_focus")
        self.assertTrue(cls.opt_in)
        self.assertEqual(cls.category, "agents")
        self.assertEqual(cls.widgets[0]["type"], "vitruvian_dev_focus.controls")

    def test_widget_registers_its_type(self):
        widget = (_PLUGIN_DIR / "widget.js").read_text("utf-8")
        self.assertIn('registerWidget("vitruvian_dev_focus.controls"', widget)

    def test_translation_keys_exist_in_en_and_fr(self):
        widget = (_PLUGIN_DIR / "widget.js").read_text("utf-8")
        plugin_py = (_PLUGIN_DIR / "plugin.py").read_text("utf-8")
        en = json.loads((_PLUGIN_DIR / "locales" / "en.json").read_text("utf-8"))
        fr = json.loads((_PLUGIN_DIR / "locales" / "fr.json").read_text("utf-8"))
        self.assertEqual(set(en), set(fr))
        # State paths and the widget type are not strings to translate.
        not_text = {"vitruvian_dev_focus.controls", "vitruvian_dev_focus.speaker_on"}
        keys = (
            set(
                re.findall(
                    r'"(vitruvian_dev_focus\.[a-z0-9_]+)"', widget + "\n" + plugin_py
                )
            )
            - not_text
        )
        self.assertTrue(keys)
        for key in keys:
            self.assertIn(key, en, f"missing {key} in en.json")
        for key, text in en.items():
            self.assertEqual(
                set(re.findall(r"\{(\w+)\}", text)),
                set(re.findall(r"\{(\w+)\}", fr[key])),
                key,
            )

    def test_license_headers(self):
        for path in [
            _PLUGIN_DIR / "plugin.py",
            _PLUGIN_DIR / "widget.js",
            _PLUGIN_DIR / "widget.css",
            Path(__file__),
        ]:
            self.assertIn(
                "Copyright (c) 2026 VitruvianSoftware",
                path.read_text("utf-8")[:200],
                path.name,
            )


if __name__ == "__main__":
    unittest.main()
