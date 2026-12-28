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

"""Unit tests for Vitruvian Hub local security & bundle patches (001, 002 & 006)."""

import asyncio
import importlib
import os
from pathlib import Path
import sys
import types
import unittest
from unittest import mock

_SERVER_DIR = Path(__file__).resolve().parent.parent / "upstream" / "server"


def _load_routes_modules():
    """Import dashhub.routes.base and dashhub.routes.extensions with stdlib stubs."""
    saved = {}

    class _HTTPException(Exception):
        pass

    class _HTTPForbidden(_HTTPException):
        def __init__(self, text=None):
            super().__init__(text or "forbidden")

    class _HTTPBadRequest(_HTTPException):
        pass

    class _HTTPNotFound(_HTTPException):
        pass

    class _HTTPNotAcceptable(_HTTPException):
        pass

    class _HTTPConflict(_HTTPException):
        pass

    class _HTTPFound(_HTTPException):
        def __init__(self, location):
            super().__init__(location)
            self.location = location
            self.cookies_set = {}

        def set_cookie(self, name, value, **kwargs):
            self.cookies_set[name] = (value, kwargs)

    class _RouteTableDef:
        def _reg(self, *_args, **_kwargs):
            return lambda fn: fn

        get = post = put = patch = delete = route = _reg

    aiohttp_web = types.ModuleType("aiohttp.web")
    aiohttp_web.AppKey = lambda *_args, **_kw: object()
    aiohttp_web.RouteTableDef = _RouteTableDef
    aiohttp_web.middleware = lambda fn: fn
    aiohttp_web.HTTPException = _HTTPException
    aiohttp_web.HTTPForbidden = _HTTPForbidden
    aiohttp_web.HTTPInternalServerError = _HTTPException
    aiohttp_web.HTTPBadRequest = _HTTPBadRequest
    aiohttp_web.HTTPNotFound = _HTTPNotFound
    aiohttp_web.HTTPNotAcceptable = _HTTPNotAcceptable
    aiohttp_web.HTTPConflict = _HTTPConflict
    aiohttp_web.HTTPFound = _HTTPFound
    aiohttp_web.json_response = lambda data, status=200, **_kw: {
        "status": status,
        "data": data,
    }

    aiohttp_mod = types.ModuleType("aiohttp")
    aiohttp_mod.web = aiohttp_web
    aiohttp_mod.ClientTimeout = lambda **kw: kw
    aiohttp_mod.ClientSession = object
    aiohttp_mod.ClientError = Exception
    aiohttp_mod.ClientResponseError = Exception
    aiohttp_mod.WSMsgType = object

    psutil_mod = types.ModuleType("psutil")
    yarl_mod = types.ModuleType("yarl")
    yarl_mod.URL = str
    quickjs_mod = types.ModuleType("quickjs")
    objc_mod = types.ModuleType("objc")
    appkit_mod = types.ModuleType("AppKit")
    appkit_mod.NSWorkspace = object
    appkit_mod.NSBitmapImageRep = object
    appkit_mod.NSPNGFileType = 0
    quartz_mod = types.ModuleType("Quartz")
    quartz_mod.kCGEventFlagMaskControl = 0x40000
    quartz_mod.kCGEventFlagMaskShift = 0x20000
    quartz_mod.kCGEventFlagMaskAlternate = 0x80000
    quartz_mod.kCGEventFlagMaskCommand = 0x100000
    quartz_mod.kCGEventLeftMouseUp = 2
    quartz_mod.kCGEventRightMouseUp = 4
    quartz_mod.kCGEventOtherMouseUp = 26
    quartz_mod.kCGScrollEventUnitLine = 0
    quartz_mod.kCGMouseEventClickState = 1
    quartz_mod.kCGEventMouseMoved = 5
    quartz_mod.kCGMouseButtonLeft = 0
    appservices_mod = types.ModuleType("ApplicationServices")
    appservices_mod.AXIsProcessTrusted = lambda: False

    pychromecast_mod = types.ModuleType("pychromecast")
    pychromecast_config = types.ModuleType("pychromecast.config")
    pychromecast_config.APP_BACKDROP = "E8C28D3C"
    pychromecast_controllers = types.ModuleType("pychromecast.controllers")
    pychromecast_dashcast = types.ModuleType("pychromecast.controllers.dashcast")
    pychromecast_dashcast.DashCastController = object
    pychromecast_discovery = types.ModuleType("pychromecast.discovery")
    pychromecast_discovery.discover_chromecasts = lambda timeout=5: ([], None)

    pil_mod = types.ModuleType("PIL")
    pil_mod.UnidentifiedImageError = Exception
    pil_submods = {}
    for attr in (
        "Image",
        "ImageChops",
        "ImageColor",
        "ImageDraw",
        "ImageEnhance",
        "ImageFilter",
        "ImageFont",
        "ImageOps",
        "ImageGrab",
    ):
        sub = types.ModuleType(f"PIL.{attr}")
        setattr(pil_mod, attr, sub)
        pil_submods[f"PIL.{attr}"] = sub

    sd_mod = types.ModuleType("StreamDeck")
    sd_dev_mgr = types.ModuleType("StreamDeck.DeviceManager")
    sd_dev_mgr.DeviceManager = object
    sd_devs = types.ModuleType("StreamDeck.Devices")
    sd_dev_base = types.ModuleType("StreamDeck.Devices.StreamDeck")
    sd_dev_base.DialEventType = object
    sd_dev_base.TouchscreenEventType = object
    sd_img_helpers = types.ModuleType("StreamDeck.ImageHelpers")
    sd_img_helpers.PILHelper = object
    sd_transport_pkg = types.ModuleType("StreamDeck.Transport")
    sd_transport = types.ModuleType("StreamDeck.Transport.Transport")

    class _TransportStub:
        class Device:
            pass

    sd_transport.Transport = _TransportStub
    sd_transport.TransportError = Exception

    stubs = {
        "aiohttp": aiohttp_mod,
        "aiohttp.web": aiohttp_web,
        "psutil": psutil_mod,
        "yarl": yarl_mod,
        "quickjs": quickjs_mod,
        "objc": objc_mod,
        "AppKit": appkit_mod,
        "Quartz": quartz_mod,
        "ApplicationServices": appservices_mod,
        "pychromecast": pychromecast_mod,
        "pychromecast.config": pychromecast_config,
        "pychromecast.controllers": pychromecast_controllers,
        "pychromecast.controllers.dashcast": pychromecast_dashcast,
        "pychromecast.discovery": pychromecast_discovery,
        "PIL": pil_mod,
        **pil_submods,
        "StreamDeck": sd_mod,
        "StreamDeck.DeviceManager": sd_dev_mgr,
        "StreamDeck.Devices": sd_devs,
        "StreamDeck.Devices.StreamDeck": sd_dev_base,
        "StreamDeck.ImageHelpers": sd_img_helpers,
        "StreamDeck.Transport": sd_transport_pkg,
        "StreamDeck.Transport.Transport": sd_transport,
    }
    for mod_name in (
        "StreamDeckMini",
        "StreamDeckNeo",
        "StreamDeckOriginalV2",
        "StreamDeckPlus",
        "StreamDeckPlusXL",
        "StreamDeckXL",
    ):
        sub = types.ModuleType(f"StreamDeck.Devices.{mod_name}")
        setattr(sub, mod_name, object)
        stubs[f"StreamDeck.Devices.{mod_name}"] = sub
    saved = {name: sys.modules.get(name) for name in stubs}
    inserted = False
    try:
        sys.modules.update(stubs)
        if str(_SERVER_DIR) not in sys.path:
            sys.path.insert(0, str(_SERVER_DIR))
            inserted = True
        routes_base = importlib.import_module("dashhub.routes.base")
        routes_ext = importlib.import_module("dashhub.routes.extensions")
        routes_web = importlib.import_module("dashhub.web")
        return aiohttp_web, routes_base, routes_ext, routes_web
    finally:
        if inserted:
            sys.path.remove(str(_SERVER_DIR))
        for name, orig in saved.items():
            if orig is None:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = orig


class _FakeRequest(dict):
    def __init__(
        self,
        path,
        *,
        method="GET",
        remote="127.0.0.1",
        host="127.0.0.1:44444",
        headers=None,
        cookies=None,
        query=None,
    ):
        super().__init__()
        self.path = path
        self.method = method
        self.remote = remote
        self.host = host
        self.headers = headers or {}
        self.cookies = cookies or {}
        self.query = query or {}
        self.app = {"refused": {}}


_LOADED = None


def _get_routes_modules():
    global _LOADED
    if _LOADED is None:
        _LOADED = _load_routes_modules()
    return _LOADED


class SecurityPatchesTest(unittest.TestCase):
    def setUp(self):
        self.web, self.routes_base, self.routes_ext, self.routes_web = (
            _get_routes_modules()
        )

    def test_paths_honors_dashhub_bundle_env(self):
        bundle_dir = str(_SERVER_DIR.parent)
        with mock.patch.dict(os.environ, {"DASHHUB_BUNDLE": bundle_dir}):
            importlib.reload(sys.modules["dashhub.paths"])
            self.assertEqual(sys.modules["dashhub.paths"].BUNDLE, Path(bundle_dir))

    def test_admin_token_enforced_on_admin_and_pc_routes(self):
        settings = {
            "port": 44444,
            "pc_ip": "192.168.1.50",
            "casts": [],
            "clients": [],
            "others": "none",
        }
        middleware = self.routes_base.guard(settings)

        async def ok_handler(_req):
            return "ok"

        with mock.patch.dict(
            os.environ, {"VITRUVIAN_HUB_ADMIN_TOKEN": "secret-token-123"}
        ):
            # Missing token on /api/admin/settings is forbidden.
            with self.assertRaises(self.web.HTTPForbidden):
                asyncio.run(middleware(_FakeRequest("/api/admin/settings"), ok_handler))

            # Missing token on PC-only route /edit is forbidden.
            with self.assertRaises(self.web.HTTPForbidden):
                asyncio.run(middleware(_FakeRequest("/edit"), ok_handler))

            # Bearer token allows /api/admin/settings.
            req_bearer = _FakeRequest(
                "/api/admin/settings",
                headers={"Authorization": "Bearer secret-token-123"},
            )
            self.assertEqual(asyncio.run(middleware(req_bearer, ok_handler)), "ok")

            # Cookie token allows /edit.
            req_cookie = _FakeRequest(
                "/edit", cookies={"vhub_admin": "secret-token-123"}
            )
            self.assertEqual(asyncio.run(middleware(req_cookie, ok_handler)), "ok")

            # One-time query ?token= redirects and sets HttpOnly SameSite=Strict cookie.
            req_query = _FakeRequest(
                "/edit", query={"token": "secret-token-123", "tab": "cast"}
            )
            resp = asyncio.run(middleware(req_query, ok_handler))
            self.assertIsInstance(resp, self.web.HTTPFound)
            self.assertEqual(resp.location, "/edit?tab=cast")
            val, kw = resp.cookies_set["vhub_admin"]
            self.assertEqual(val, "secret-token-123")
            self.assertTrue(kw.get("httponly"))
            self.assertEqual(kw.get("samesite"), "Strict")

    def test_marketplace_endpoints_gated_by_env(self):
        async def _json_raise():
            raise AssertionError(
                "handler should not read body when marketplace is disabled"
            )

        req = types.SimpleNamespace(json=_json_raise, content_type="application/json")

        with mock.patch.dict(os.environ, {"VITRUVIAN_HUB_MARKETPLACE": "0"}):
            res_install = asyncio.run(self.routes_ext.market_install(req))
            self.assertEqual(res_install["status"], 403)
            res_manual = asyncio.run(self.routes_ext.market_manual(req))
            self.assertEqual(res_manual["status"], 403)

    def test_client_token_forces_control_role_and_blocks_admin(self):
        settings = {
            "port": 44444,
            "pc_ip": "192.168.1.50",
            "casts": [],
            "clients": [],
            "others": "none",
        }
        middleware = self.routes_base.guard(settings)

        async def ok_handler(req):
            return req

        with mock.patch.dict(
            os.environ,
            {
                "VITRUVIAN_HUB_ADMIN_TOKEN": "admin-secret-123",
                "VITRUVIAN_HUB_CLIENT_TOKEN": "client-secret-456",
            },
        ):
            # Valid client header from loopback forces role="control" and phone_client=True.
            req_root = _FakeRequest(
                "/",
                headers={
                    "Host": "127.0.0.1:44444",
                    "Origin": "http://127.0.0.1:44444",
                    "X-Vitruvian-Hub-Client": "client-secret-456",
                },
            )
            res = asyncio.run(middleware(req_root, ok_handler))
            self.assertEqual(res["role"], "control")
            self.assertTrue(res.get("phone_client"))

            # Control actions (POST /api/press/...) work with rewritten Origin and Host.
            req_press = _FakeRequest(
                "/api/press/w1",
                method="POST",
                headers={
                    "Host": "127.0.0.1:44444",
                    "Origin": "http://127.0.0.1:44444",
                    "X-Vitruvian-Hub-Client": "client-secret-456",
                },
            )
            res_press = asyncio.run(middleware(req_press, ok_handler))
            self.assertEqual(res_press["role"], "control")

            # Admin and PC-only routes remain 403 Forbidden, even with admin bearer/cookie!
            for blocked_path in (
                "/api/admin/settings",
                "/api/admin/deck",
                "/edit",
                "/setup",
                "/app",
            ):
                req_blocked = _FakeRequest(
                    blocked_path,
                    headers={
                        "Host": "127.0.0.1:44444",
                        "Origin": "http://127.0.0.1:44444",
                        "X-Vitruvian-Hub-Client": "client-secret-456",
                        "Authorization": "Bearer admin-secret-123",
                    },
                    cookies={"vhub_admin": "admin-secret-123"},
                )
                with self.assertRaises(self.web.HTTPForbidden, msg=blocked_path):
                    asyncio.run(middleware(req_blocked, ok_handler))

            # Wrong client token from loopback must be rejected (never falls back to admin).
            req_wrong = _FakeRequest(
                "/",
                headers={"X-Vitruvian-Hub-Client": "wrong-token"},
            )
            with self.assertRaises(self.web.HTTPForbidden):
                asyncio.run(middleware(req_wrong, ok_handler))

    def test_client_meta_and_manifest_respect_control_role(self):
        settings = {
            "port": 44444,
            "pc_ip": "192.168.1.50",
            "casts": [],
            "clients": [{"ip": "192.168.1.77", "can": "view"}],
            "others": "none",
        }
        middleware = self.routes_base.guard(settings)

        class _StubHost:
            def __init__(self):
                self.plugins = {}
                self.mirror = None
                self.me = None
                self.deck = {
                    "profiles": [{"id": "work", "name": "Work"}],
                    "pages": [
                        {"id": "main", "name": "Main", "icon": "grid", "widgets": []}
                    ],
                    "apis": [
                        {
                            "id": "api1",
                            "name": "SecretAPI",
                            "every": 60,
                            "open": True,
                            "enabled": True,
                            "headers": {"Authorization": "Bearer secret"},
                            "body": "secret-body",
                        }
                    ],
                }

            def manifest(self, admin):
                return {"plugins": [{"id": "p", "admin_seen": admin}]}

        host = _StubHost()

        async def call_meta(req):
            req.app["host"] = host
            req.app["settings"] = settings
            return await self.routes_web.client_meta(req)

        async def call_manifest(req):
            req.app["host"] = host
            req.app["settings"] = settings
            return await self.routes_web.manifest(req)

        with mock.patch.dict(
            os.environ, {"VITRUVIAN_HUB_CLIENT_TOKEN": "client-secret-456"}
        ):
            req_client = _FakeRequest(
                "/api/client/meta",
                headers={"X-Vitruvian-Hub-Client": "client-secret-456"},
            )
            meta_resp = asyncio.run(middleware(req_client, call_meta))
            self.assertEqual(meta_resp["status"], 200)
            self.assertEqual(
                meta_resp["data"]["profiles"], [{"id": "work", "name": "Work"}]
            )
            self.assertEqual(
                meta_resp["data"]["pages"],
                [{"id": "main", "name": "Main", "icon": "grid"}],
            )

            req_manifest = _FakeRequest(
                "/api/manifest",
                headers={"X-Vitruvian-Hub-Client": "client-secret-456"},
            )
            man_resp = asyncio.run(middleware(req_manifest, call_manifest))
            self.assertEqual(man_resp["data"]["access"], "control")
            self.assertFalse(man_resp["data"]["plugins"][0]["admin_seen"])

            # View-only client must be forbidden on /api/client/meta.
            req_view = _FakeRequest("/api/client/meta", remote="192.168.1.77")
            with self.assertRaises(self.web.HTTPForbidden):
                asyncio.run(middleware(req_view, call_meta))

            # _screen_deck redacts API headers/body when role != "admin".
            redacted = self.routes_web._screen_deck(host.deck, "control", req_client)
            self.assertNotIn("headers", redacted["apis"][0])
            self.assertNotIn("body", redacted["apis"][0])

    def test_view_redaction_reaches_plugins_with_underscored_ids(self):
        """Patch 009: state from claude_questions, vitruvian_telemetry and vitruvian_pagerduty
        (ids holding `_`) still goes through that plugin's redact() on a view-only screen."""

        class _Redacting:
            def __init__(self, pid):
                self.pid = pid

            def redact(self, key, value):
                return {"redacted_by": self.pid, "key": key}

        Host = self.routes_web.Host
        host = object.__new__(Host)
        host.plugins = {
            pid: _Redacting(pid)
            for pid in (
                "agents",
                "claude_questions",
                "vitruvian_telemetry",
                "vitruvian_pagerduty",
                "vitruvian",
            )
        }
        state = {
            "vitruvian_pagerduty": {"incidents": [{"title": "secret"}]},
            "vitruvian_telemetry": {"providers": []},
            "claude_questions": {"pending": ["secret"]},
            "agents_approvals": {"r1": {}},
            "vitruvian_pagerduty_feed": [],
            "unowned_key": {"x": 1},
        }
        seen = host.visible(state, "view")
        self.assertEqual(
            seen["vitruvian_pagerduty"]["redacted_by"], "vitruvian_pagerduty"
        )
        self.assertEqual(
            seen["vitruvian_telemetry"]["redacted_by"], "vitruvian_telemetry"
        )
        self.assertEqual(seen["claude_questions"]["redacted_by"], "claude_questions")
        self.assertEqual(seen["agents_approvals"]["redacted_by"], "agents")
        self.assertEqual(
            seen["vitruvian_pagerduty_feed"]["redacted_by"], "vitruvian_pagerduty"
        )
        self.assertEqual(seen["unowned_key"], {"x": 1})
        # control/admin screens get the state untouched.
        self.assertIs(host.visible(state, "control"), state)


if __name__ == "__main__":
    unittest.main()
