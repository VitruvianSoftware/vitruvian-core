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

"""Unit tests for dashhub.net cached SSLContexts, env-only proxy handling, and HTTP/TLS call sites."""

import asyncio
import base64
import http.server
import importlib.util
import io
import json
import os
from pathlib import Path
import ssl
import sys
import tempfile
import threading
import types
import unittest
from unittest import mock
import urllib.request

_HUB_DIR = Path(__file__).resolve().parent.parent
_SERVER_DIR = _HUB_DIR / "upstream" / "server"
_PLUGINS_DIR = _HUB_DIR / "upstream" / "plugins"


def _ensure_server_on_path():
    server_str = str(_SERVER_DIR)
    if server_str not in sys.path:
        sys.path.insert(0, server_str)


def _load_plugin_module(name, path, extra_stubs=None):
    _ensure_server_on_path()
    saved = {}
    aiohttp_web = types.ModuleType("aiohttp.web")
    aiohttp_mod = types.ModuleType("aiohttp")
    aiohttp_mod.web = aiohttp_web
    aiohttp_mod.ClientTimeout = lambda **kw: kw
    aiohttp_mod.ClientError = Exception
    aiohttp_mod.ClientConnectorCertificateError = ssl.SSLCertVerificationError
    aiohttp_mod.TooManyRedirects = Exception
    aiohttp_mod.ClientConnectorDNSError = Exception
    aiohttp_mod.ClientSession = object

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

    stubs = {
        "aiohttp": aiohttp_mod,
        "aiohttp.web": aiohttp_web,
        "psutil": types.ModuleType("psutil"),
        "PIL": pil_mod,
        **pil_submods,
    }
    if extra_stubs:
        stubs.update(extra_stubs)

    for key, mod in stubs.items():
        saved[key] = sys.modules.get(key)
        sys.modules[key] = mod
    try:
        spec = importlib.util.spec_from_file_location(name, path)
        mod = importlib.util.module_from_spec(spec)
        assert spec.loader is not None
        spec.loader.exec_module(mod)
        return mod
    finally:
        for key, prev in saved.items():
            if prev is None:
                sys.modules.pop(key, None)
            else:
                sys.modules[key] = prev


class _RecordingHandler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self._handle("GET")

    def do_POST(self):
        self._handle("POST")

    def _handle(self, method):
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else b""
        self.server.records.append(
            {
                "method": method,
                "path": self.path,
                "proxy_auth": self.headers.get("Proxy-Authorization"),
                "body": body,
            }
        )
        if self.path.startswith("/status/"):
            code = int(self.path.split("/")[2])
            self.send_response(code)
            self.send_header("Retry-After", "120")
            self.send_header("Content-Length", "2")
            self.end_headers()
            self.wfile.write(b"{}")
            return
        payload = json.dumps({"ok": True, "path": self.path, "method": method}).encode(
            "utf-8"
        )
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, format, *args):
        return


def _start_server():
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _RecordingHandler)
    server.records = []
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server


class CachedSslContextTests(unittest.TestCase):
    def setUp(self):
        _ensure_server_on_path()
        import dashhub.net as net

        self.net = net
        net._ssl_context.cache_clear()
        net._opener_for.cache_clear()

    def test_default_ssl_context_is_cached_and_verifies(self):
        real_create = ssl.create_default_context
        with mock.patch("ssl.create_default_context", wraps=real_create) as spy:
            first = self.net.ssl_context()
            second = self.net.ssl_context()
        self.assertIs(first, second)
        self.assertEqual(spy.call_count, 1)
        self.assertEqual(first.verify_mode, ssl.CERT_REQUIRED)
        self.assertTrue(first.check_hostname)

    def test_alpn_and_cafile_variants_are_cached_separately(self):
        a1 = self.net.ssl_context(alpn=["h2"])
        a2 = self.net.ssl_context(alpn=("h2",))
        plain = self.net.ssl_context()
        self.assertIs(a1, a2)
        self.assertIsNot(a1, plain)
        self.assertEqual(a1.verify_mode, ssl.CERT_REQUIRED)
        self.assertTrue(a1.check_hostname)

    def test_insecure_context_is_cached_and_rejects_cafile_or_alpn(self):
        ins1 = self.net.ssl_context(insecure=True)
        ins2 = self.net.ssl_context(insecure=True)
        self.assertIs(ins1, ins2)
        self.assertIsNot(ins1, self.net.ssl_context())
        self.assertEqual(ins1.verify_mode, ssl.CERT_NONE)
        self.assertFalse(ins1.check_hostname)
        with self.assertRaises(ValueError):
            self.net.ssl_context(cafile="/tmp/ca.pem", insecure=True)
        with self.assertRaises(ValueError):
            self.net.ssl_context(alpn=("h2",), insecure=True)


class EnvProxyUrlopenTests(unittest.TestCase):
    def setUp(self):
        _ensure_server_on_path()
        import dashhub.net as net

        self.net = net
        net._ssl_context.cache_clear()
        net._opener_for.cache_clear()
        self.direct = _start_server()
        self.proxy = _start_server()

    def tearDown(self):
        self.direct.shutdown()
        self.direct.server_close()
        self.proxy.shutdown()
        self.proxy.server_close()

    def _forbid_scproxy_patches(self):
        def boom(*_args, **_kwargs):
            raise AssertionError("_scproxy must never be called")

        stack = [
            mock.patch.object(
                urllib.request,
                "getproxies_macosx_sysconf",
                side_effect=boom,
                create=True,
            ),
            mock.patch.object(
                urllib.request,
                "proxy_bypass_macosx_sysconf",
                side_effect=boom,
                create=True,
            ),
            mock.patch.object(urllib.request, "getproxies", side_effect=boom),
            mock.patch.object(urllib.request, "proxy_bypass", side_effect=boom),
        ]
        try:
            import _scproxy

            stack.append(mock.patch.object(_scproxy, "_get_proxies", side_effect=boom))
            stack.append(
                mock.patch.object(_scproxy, "_get_proxy_settings", side_effect=boom)
            )
        except ImportError:
            pass
        return stack

    def test_direct_and_cached_opener_without_scproxy(self):
        clean_env = {
            k: v for k, v in os.environ.items() if not k.lower().endswith("_proxy")
        }
        url = f"http://127.0.0.1:{self.direct.server_port}/usage"
        patches = self._forbid_scproxy_patches()
        with mock.patch.dict(os.environ, clean_env, clear=True):
            for p in patches:
                p.start()
            try:
                with self.net.urlopen(url, timeout=2) as r1:
                    self.assertTrue(json.loads(r1.read())["ok"])
                with self.net.urlopen(url, timeout=2) as r2:
                    self.assertTrue(json.loads(r2.read())["ok"])
            finally:
                for p in reversed(patches):
                    p.stop()
        self.assertEqual(len(self.direct.records), 2)
        self.assertEqual(self.net._opener_for.cache_info().hits, 1)

    def test_http_proxy_auth_and_no_proxy_without_scproxy(self):
        clean_env = {
            k: v for k, v in os.environ.items() if not k.lower().endswith("_proxy")
        }
        clean_env["HTTP_PROXY"] = f"http://u%40:p%3A@127.0.0.1:{self.proxy.server_port}"
        clean_env["NO_PROXY"] = "localhost,127.0.0.1"
        patches = self._forbid_scproxy_patches()
        with mock.patch.dict(os.environ, clean_env, clear=True):
            for p in patches:
                p.start()
            try:
                with self.net.urlopen("http://remote.invalid/hello", timeout=2) as resp:
                    self.assertEqual(
                        json.loads(resp.read())["path"], "http://remote.invalid/hello"
                    )
                with self.net.urlopen(
                    f"http://127.0.0.1:{self.direct.server_port}/bypass", timeout=2
                ) as resp:
                    self.assertEqual(json.loads(resp.read())["path"], "/bypass")
            finally:
                for p in reversed(patches):
                    p.stop()
        self.assertEqual(len(self.proxy.records), 1)
        expected_auth = "Basic " + base64.b64encode(b"u@:p:").decode("ascii")
        self.assertEqual(self.proxy.records[0]["proxy_auth"], expected_auth)
        self.assertEqual(len(self.direct.records), 1)

    def test_all_proxy_routes_without_scproxy(self):
        clean_env = {
            k: v for k, v in os.environ.items() if not k.lower().endswith("_proxy")
        }
        clean_env["ALL_PROXY"] = f"http://127.0.0.1:{self.proxy.server_port}"
        patches = self._forbid_scproxy_patches()
        with mock.patch.dict(os.environ, clean_env, clear=True):
            for p in patches:
                p.start()
            try:
                with self.net.urlopen(
                    "http://example.invalid/all-proxy", timeout=2
                ) as resp:
                    self.assertEqual(
                        json.loads(resp.read())["path"],
                        "http://example.invalid/all-proxy",
                    )
            finally:
                for p in reversed(patches):
                    p.stop()
        self.assertEqual(len(self.proxy.records), 1)

    def test_opener_wires_cached_ssl_context(self):
        opener = self.net._opener_for((), None)
        https_handlers = [
            h for h in opener.handlers if isinstance(h, urllib.request.HTTPSHandler)
        ]
        self.assertEqual(len(https_handlers), 1)
        self.assertIs(https_handlers[0]._context, self.net.ssl_context())


class PluginAndClientSessionTests(unittest.TestCase):
    def setUp(self):
        _ensure_server_on_path()
        import dashhub.net as net

        self.net = net
        net._ssl_context.cache_clear()

    def test_websites_and_printers_use_cached_contexts(self):
        websites = _load_plugin_module(
            "dashhub_test_websites", _PLUGINS_DIR / "websites" / "plugin.py"
        )
        printers_pkg = types.ModuleType("dashhub_test_printers_pkg")
        printers_pkg.__path__ = [str(_PLUGINS_DIR / "printers")]
        mqtt_mod = types.ModuleType("dashhub_test_printers_pkg.mqtt")
        mqtt_mod.MqttClient = object
        printers = _load_plugin_module(
            "dashhub_test_printers_pkg.plugin",
            _PLUGINS_DIR / "printers" / "plugin.py",
            extra_stubs={
                "dashhub_test_printers_pkg": printers_pkg,
                "dashhub_test_printers_pkg.mqtt": mqtt_mod,
            },
        )
        self.assertIs(websites.tls_context(), self.net.ssl_context())
        self.assertIs(printers.insecure_tls(), self.net.ssl_context(insecure=True))

    def test_mail_connect_passes_cached_ssl_context(self):
        mail = _load_plugin_module(
            "dashhub_test_mail", _PLUGINS_DIR / "mail" / "plugin.py"
        )
        captured = {}

        class FakeImap:
            def __init__(self, host, port, ssl_context=None, timeout=None):
                captured["ssl_context"] = ssl_context

        with mock.patch.object(mail, "IMAP4_SSL", FakeImap):
            mail.connect("imap.example.com", 993)
        self.assertIs(captured["ssl_context"], self.net.ssl_context())

    def test_googlehome_grpc_uses_cached_certifi_alpn_context(self):
        with tempfile.NamedTemporaryFile("wb") as fake_ca:
            certifi_mod = types.ModuleType("certifi")
            certifi_mod.where = lambda: fake_ca.name
            h2_mod = types.ModuleType("h2")
            h2_cfg = types.ModuleType("h2.config")
            h2_conn = types.ModuleType("h2.connection")
            h2_ev = types.ModuleType("h2.events")
            h2_exc = types.ModuleType("h2.exceptions")
            h2_stubs = {
                "certifi": certifi_mod,
                "h2": h2_mod,
                "h2.config": h2_cfg,
                "h2.connection": h2_conn,
                "h2.events": h2_ev,
                "h2.exceptions": h2_exc,
            }
            googlehome = _load_plugin_module(
                "dashhub_test_googlehome",
                _PLUGINS_DIR / "googlehome" / "plugin.py",
                extra_stubs=h2_stubs,
            )
            seen_ssl = []

            async def fake_open(host, port, ssl=None, server_hostname=None):
                seen_ssl.append(ssl)
                raise RuntimeError("stop-before-h2")

            async def run():
                for _ in range(2):
                    with self.assertRaises(RuntimeError):
                        await googlehome.grpc(
                            "assistant.invalid", "/assist", b"", "tok"
                        )

            with (
                mock.patch.dict(sys.modules, h2_stubs),
                mock.patch.object(
                    googlehome.certifi, "where", return_value=fake_ca.name
                ),
                mock.patch.object(
                    self.net.ssl,
                    "create_default_context",
                    side_effect=lambda cafile=None: ssl.SSLContext(
                        ssl.PROTOCOL_TLS_CLIENT
                    ),
                ),
                mock.patch("asyncio.open_connection", side_effect=fake_open),
            ):
                asyncio.run(run())

            self.assertEqual(len(seen_ssl), 2)
            self.assertIs(seen_ssl[0], seen_ssl[1])
            self.assertIs(
                seen_ssl[0], self.net.ssl_context(cafile=fake_ca.name, alpn=("h2",))
            )

    def test_agents_accounts_and_quotas_use_net_urlopen(self):
        pkg = types.ModuleType("dashhub_test_agents")
        pkg.__path__ = [str(_PLUGINS_DIR / "agents")]
        sys.modules["dashhub_test_agents"] = pkg
        try:
            spec_acc = importlib.util.spec_from_file_location(
                "dashhub_test_agents.accounts", _PLUGINS_DIR / "agents" / "accounts.py"
            )
            accounts = importlib.util.module_from_spec(spec_acc)
            sys.modules["dashhub_test_agents.accounts"] = accounts
            assert spec_acc.loader is not None
            spec_acc.loader.exec_module(accounts)

            spec_q = importlib.util.spec_from_file_location(
                "dashhub_test_agents.quotas", _PLUGINS_DIR / "agents" / "quotas.py"
            )
            quotas = importlib.util.module_from_spec(spec_q)
            sys.modules["dashhub_test_agents.quotas"] = quotas
            assert spec_q.loader is not None
            spec_q.loader.exec_module(quotas)
        finally:
            sys.modules.pop("dashhub_test_agents.quotas", None)
            sys.modules.pop("dashhub_test_agents.accounts", None)
            sys.modules.pop("dashhub_test_agents", None)

        srv = _start_server()
        try:
            res_a = accounts._call(
                f"http://127.0.0.1:{srv.server_port}/acc", {"X-Test": "1"}
            )
            res_q = quotas._get(
                f"http://127.0.0.1:{srv.server_port}/quota", {"X-Test": "2"}
            )
            self.assertTrue(res_a["ok"])
            self.assertTrue(res_q["ok"])
            with self.assertRaises(accounts.Stale):
                accounts._call(f"http://127.0.0.1:{srv.server_port}/status/401", {})
            with self.assertRaises(accounts.Later):
                quotas._get(f"http://127.0.0.1:{srv.server_port}/status/429", {})
        finally:
            srv.shutdown()
            srv.server_close()

    def test_statusline_posts_via_http_client_without_urllib_request(self):
        srv = _start_server()
        try:
            spec = importlib.util.spec_from_file_location(
                "dashhub_test_statusline", _PLUGINS_DIR / "agents" / "statusline.py"
            )
            mod = importlib.util.module_from_spec(spec)
            assert spec.loader is not None
            payload = json.dumps(
                {"model": {"display_name": "Claude"}, "rate_limits": {}}
            )
            with (
                mock.patch.object(sys, "argv", ["statusline.py", str(srv.server_port)]),
                mock.patch.object(
                    sys,
                    "stdin",
                    io.TextIOWrapper(
                        io.BytesIO(payload.encode("utf-8")), encoding="utf-8"
                    ),
                ),
                mock.patch.object(
                    sys,
                    "stdout",
                    io.TextIOWrapper(io.BytesIO(), encoding="utf-8"),
                ),
                mock.patch(
                    "urllib.request.urlopen",
                    side_effect=AssertionError(
                        "urllib.request.urlopen must not be used"
                    ),
                ),
            ):
                spec.loader.exec_module(mod)
            self.assertEqual(len(srv.records), 1)
            self.assertEqual(srv.records[0]["path"], "/p/agents/statusline")
            self.assertEqual(srv.records[0]["body"].decode("utf-8"), payload)
        finally:
            srv.shutdown()
            srv.server_close()

    def test_client_session_stub_and_connector_in_async_loop(self):
        class MinimalSession:
            def __init__(self, **kwargs):
                self.kwargs = kwargs

        stub_minimal = types.ModuleType("aiohttp")
        stub_minimal.ClientSession = MinimalSession
        with mock.patch.dict(sys.modules, {"aiohttp": stub_minimal}):
            sess = self.net.client_session(timeout=5)
            self.assertEqual(sess.kwargs, {"timeout": 5})

        class FakeConnector:
            def __init__(self, *, ssl=None):
                self.ssl = ssl

        stub_full = types.ModuleType("aiohttp")
        stub_full.TCPConnector = FakeConnector
        stub_full.ClientSession = MinimalSession

        async def run():
            with mock.patch.dict(sys.modules, {"aiohttp": stub_full}):
                return self.net.client_session(trust_env=True, timeout=10)

        sess2 = asyncio.run(run())
        self.assertTrue(sess2.kwargs["trust_env"])
        self.assertIs(sess2.kwargs["connector"].ssl, self.net.ssl_context())


if __name__ == "__main__":
    unittest.main()
