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

"""Unit tests for Vitruvian Hub local security & bundle patches (001 & 002)."""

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
    stub_names = (
        "aiohttp",
        "aiohttp.web",
        "psutil",
        "yarl",
        "quickjs",
        "objc",
        "AppKit",
        "Quartz",
        "ApplicationServices",
        "pychromecast",
        "pychromecast.config",
        "pychromecast.controllers",
        "pychromecast.controllers.dashcast",
        "pychromecast.discovery",
    )
    for name in stub_names:
        saved[name] = sys.modules.get(name)

    class _HTTPForbidden(Exception):
        def __init__(self, text=None):
            super().__init__(text or "forbidden")

    class _HTTPBadRequest(Exception):
        pass

    class _HTTPFound(Exception):
        def __init__(self, location):
            super().__init__(location)
            self.location = location
            self.cookies_set = {}

        def set_cookie(self, name, value, **kwargs):
            self.cookies_set[name] = (value, kwargs)

    class _RouteTableDef:
        def _reg(self, *_args, **_kwargs):
            return lambda fn: fn

        get = post = put = delete = route = _reg

    aiohttp_web = types.ModuleType("aiohttp.web")
    aiohttp_web.RouteTableDef = _RouteTableDef
    aiohttp_web.middleware = lambda fn: fn
    aiohttp_web.HTTPForbidden = _HTTPForbidden
    aiohttp_web.HTTPBadRequest = _HTTPBadRequest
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
    }
    inserted = False
    try:
        sys.modules.update(stubs)
        if str(_SERVER_DIR) not in sys.path:
            sys.path.insert(0, str(_SERVER_DIR))
            inserted = True
        routes_base = importlib.import_module("dashhub.routes.base")
        routes_ext = importlib.import_module("dashhub.routes.extensions")
        return aiohttp_web, routes_base, routes_ext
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


class SecurityPatchesTest(unittest.TestCase):
    def setUp(self):
        self.web, self.routes_base, self.routes_ext = _load_routes_modules()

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


if __name__ == "__main__":
    unittest.main()
