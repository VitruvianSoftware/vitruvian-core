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

"""Unit tests for Vitruvian Hub's vitruvian_cluster plugin."""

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
_PLUGIN_DIR = _UPSTREAM / "plugins" / "vitruvian_cluster"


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
    aiohttp_mod.ClientTimeout = lambda total=None: ("timeout", total)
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

        def t(self, text, **_values):
            return text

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
        "vitruvian_cluster_plugin", _PLUGIN_DIR / "plugin.py"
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

NODES = {
    "items": [
        {
            "metadata": {
                "name": "cp-1",
                "labels": {"node-role.kubernetes.io/control-plane": "true"},
            },
            "spec": {},
            "status": {
                "conditions": [
                    {"type": "Ready", "status": "True"},
                    {"type": "DiskPressure", "status": "False"},
                ],
                "addresses": [{"type": "InternalIP", "address": "10.0.0.5"}],
                "nodeInfo": {"kubeletVersion": "v1.33.1+k3s1"},
            },
        },
        {
            "metadata": {"name": "w-1", "labels": {}},
            "spec": {"unschedulable": True},
            "status": {
                "conditions": [
                    {"type": "Ready", "status": "False"},
                    {"type": "DiskPressure", "status": "True"},
                ],
                "addresses": [{"type": "InternalIP", "address": "10.0.0.6"}],
            },
        },
    ]
}
PODS = {
    "items": [
        {
            "metadata": {"name": "ok", "namespace": "a"},
            "status": {
                "phase": "Running",
                "containerStatuses": [{"restartCount": 0, "state": {"running": {}}}],
            },
        },
        {
            "metadata": {"name": "done", "namespace": "a"},
            "status": {"phase": "Succeeded"},
        },
        {
            "metadata": {"name": "crash", "namespace": "b"},
            "status": {
                "phase": "Running",
                "containerStatuses": [
                    {
                        "restartCount": 7,
                        "state": {"waiting": {"reason": "CrashLoopBackOff"}},
                    }
                ],
            },
        },
        {
            "metadata": {"name": "stuck", "namespace": "b"},
            "status": {"phase": "Pending"},
        },
    ]
}
APPS = {
    "items": [
        {
            "metadata": {"name": "good"},
            "spec": {"destination": {"namespace": "x"}},
            "status": {"sync": {"status": "Synced"}, "health": {"status": "Healthy"}},
        },
        {
            "metadata": {"name": "bad"},
            "spec": {"destination": {"namespace": "secret-ns"}},
            "status": {
                "sync": {"status": "OutOfSync"},
                "health": {"status": "Degraded"},
            },
        },
    ]
}
ALERTS = [
    {
        "labels": {"alertname": "Watchdog", "severity": "none"},
        "status": {"state": "suppressed"},
    },
    {
        "labels": {"alertname": "NodeDown", "severity": "critical"},
        "annotations": {"summary": "node cp-1 down"},
        "status": {"state": "active"},
    },
    {
        "labels": {"alertname": "DiskLow", "severity": "warning"},
        "status": {"state": "active"},
    },
]


def _req(role="admin", origin=None, host="127.0.0.1:45286"):
    headers = {"Origin": origin} if origin else {}
    return types.SimpleNamespace(
        headers=headers, host=host, get=lambda k: role if k == "role" else None
    )


class _FakeProc:
    def __init__(self, out=b"{}", code=0, hang=False):
        self._out, self.returncode, self._hang, self.killed = out, code, hang, False

    async def communicate(self):
        if self._hang:
            await asyncio.sleep(3600)
        return self._out, b""

    def kill(self):
        self.killed = True

    async def wait(self):
        return self.returncode


def _plugin(**config):
    plugin = MOD.VitruvianCluster(host=None, folder=_PLUGIN_DIR)
    asyncio.run(plugin.start())
    plugin.config = {"argocd_namespace": "argocd", **config}
    return plugin


class ParsingTest(unittest.TestCase):
    def test_nodes(self):
        nodes = MOD.parse_nodes(NODES)
        self.assertEqual((nodes["total"], nodes["ready"]), (2, 1))
        self.assertEqual(nodes["items"][0]["name"], "w-1")  # not-ready first
        self.assertEqual(nodes["items"][0]["pressure"], ["DiskPressure"])
        self.assertEqual(nodes["items"][1]["roles"], ["control-plane"])
        self.assertEqual(MOD.parse_nodes(None)["total"], 0)

    def test_pods_only_lists_unhealthy(self):
        pods = MOD.parse_pods(PODS)
        self.assertEqual((pods["total"], pods["unhealthy"]), (4, 2))
        self.assertEqual(
            {p["name"]: p["reason"] for p in pods["items"]},
            {"crash": "CrashLoopBackOff", "stuck": "Pending"},
        )
        self.assertEqual(pods["items"][0]["restarts"], 7)

    def test_apps(self):
        apps = MOD.parse_apps(APPS)
        self.assertEqual((apps["total"], apps["healthy"]), (2, 1))
        self.assertEqual([a["name"] for a in apps["items"]], ["bad"])
        self.assertEqual(apps["items"][0]["namespace"], "secret-ns")

    def test_alerts_skip_silenced(self):
        alerts = MOD.parse_alerts(ALERTS)
        self.assertEqual(alerts["firing"], 2)
        self.assertEqual([a["name"] for a in alerts["items"]], ["NodeDown", "DiskLow"])
        self.assertEqual(MOD.parse_alerts({"not": "a list"})["firing"], 0)

    def test_overall(self):
        base = {
            "reachable": True,
            "nodes": {"total": 2, "ready": 2},
            "pods": {"unhealthy": 0},
            "apps": {"total": 1, "healthy": 1},
            "alerts": {"firing": 0, "items": []},
        }
        self.assertEqual(MOD.overall(base), "ok")
        self.assertEqual(MOD.overall({**base, "pods": {"unhealthy": 1}}), "degraded")
        self.assertEqual(
            MOD.overall({**base, "nodes": {"total": 2, "ready": 0}}), "down"
        )
        self.assertEqual(
            MOD.overall(
                {**base, "alerts": {"firing": 1, "items": [{"severity": "critical"}]}}
            ),
            "down",
        )
        self.assertEqual(MOD.overall({**base, "reachable": False}), "offline")


class KubectlTest(unittest.TestCase):
    def test_argv_is_a_list_with_validated_parts(self):
        argv = MOD.kubectl_args(
            "/bin/kubectl",
            "applications.argoproj.io",
            context="lab",
            namespace="argocd",
        )
        self.assertEqual(
            argv,
            [
                "/bin/kubectl",
                "--request-timeout=10s",
                "--context",
                "lab",
                "get",
                "applications.argoproj.io",
                "-n",
                "argocd",
                "-o",
                "json",
            ],
        )
        self.assertIn("-A", MOD.kubectl_args("k", "pods", all_namespaces=True))
        for bad in ("--token=x", "a b", "a;rm -rf"):
            with self.assertRaises(ValueError):
                MOD.kubectl_args("k", "nodes", context=bad)
        for bad in ("Argo CD", "-A", "a;b", "UPPER"):
            with self.assertRaises(ValueError):
                MOD.kubectl_args("k", "applications.argoproj.io", namespace=bad)

    def test_binary_order(self):
        with tempfile.TemporaryDirectory() as tmp:
            env_bin, set_bin = Path(tmp, "env-kubectl"), Path(tmp, "set-kubectl")
            for p in (env_bin, set_bin):
                p.write_text("#!/bin/sh\n", "utf-8")
                p.chmod(0o755)
            self.assertEqual(
                MOD.kubectl_binary(str(set_bin), {"KUBECTL_BIN": str(env_bin)}),
                str(env_bin),
            )
            self.assertEqual(
                MOD.kubectl_binary(str(set_bin), {"KUBECTL_BIN": "relative/kubectl"}),
                str(set_bin),
            )
            with mock.patch.object(MOD, "KUBECTL_FALLBACKS", ()):
                self.assertIsNone(MOD.kubectl_binary("/nope", {"PATH": ""}))

    def test_fetch_parses_cluster_output(self):
        outputs = {"nodes": NODES, "pods": PODS, "applications.argoproj.io": APPS}
        calls = []

        async def fake_exec(*argv, **kw):
            calls.append((argv, kw))
            return _FakeProc(json.dumps(outputs[argv[argv.index("get") + 1]]).encode())

        plugin = _plugin(kubeconfig_context="lab")
        with (
            mock.patch.object(MOD, "kubectl_binary", return_value="/bin/kubectl"),
            mock.patch.object(MOD.asyncio, "create_subprocess_exec", fake_exec),
        ):
            state = asyncio.run(plugin._fetch())
        self.assertTrue(state["reachable"])
        self.assertEqual(state["status"], "degraded")
        self.assertEqual(
            (
                state["nodes"]["ready"],
                state["apps"]["healthy"],
                state["pods"]["unhealthy"],
            ),
            (1, 1, 2),
        )
        self.assertEqual(len(calls), 3)
        self.assertTrue(all("shell" not in kw for _, kw in calls))
        self.assertTrue(all(isinstance(a, str) for argv, _ in calls for a in argv))

    def test_missing_cli_falls_back_offline(self):
        plugin = _plugin()
        with mock.patch.object(MOD, "kubectl_binary", return_value=None):
            state = asyncio.run(plugin._fetch())
        self.assertFalse(state["reachable"])
        self.assertEqual(
            (state["error"], state["status"]), ("kubectl_missing", "offline")
        )

    def test_spawn_failure_unreachable_and_bad_output(self):
        plugin = _plugin()

        async def oserror(*_a, **_k):
            raise FileNotFoundError()

        def returning(proc):
            async def fake(*_a, **_k):
                return proc

            return fake

        with mock.patch.object(MOD, "kubectl_binary", return_value="/bin/kubectl"):
            with mock.patch.object(MOD.asyncio, "create_subprocess_exec", oserror):
                self.assertEqual(
                    asyncio.run(plugin._fetch())["error"], "kubectl_missing"
                )
            with mock.patch.object(
                MOD.asyncio, "create_subprocess_exec", returning(_FakeProc(b"", 1))
            ):
                self.assertEqual(asyncio.run(plugin._fetch())["error"], "unreachable")
            with mock.patch.object(
                MOD.asyncio, "create_subprocess_exec", returning(_FakeProc(b"not json"))
            ):
                self.assertEqual(asyncio.run(plugin._fetch())["error"], "bad_output")

    def test_timeout_kills_process(self):
        plugin = _plugin()
        proc = _FakeProc(hang=True)

        async def fake(*_a, **_k):
            return proc

        with (
            mock.patch.object(MOD, "kubectl_binary", return_value="/bin/kubectl"),
            mock.patch.object(MOD.asyncio, "create_subprocess_exec", fake),
            mock.patch.object(MOD, "KUBECTL_TIMEOUT", 0.05),
        ):
            state = asyncio.run(plugin._fetch())
        self.assertEqual(state["error"], "timeout")
        self.assertTrue(proc.killed)

    def test_bad_context_never_spawns(self):
        plugin = _plugin(kubeconfig_context="--server=http://evil")
        spawn = mock.AsyncMock()
        with (
            mock.patch.object(MOD, "kubectl_binary", return_value="/bin/kubectl"),
            mock.patch.object(MOD.asyncio, "create_subprocess_exec", spawn),
        ):
            state = asyncio.run(plugin._fetch())
        spawn.assert_not_called()
        self.assertEqual(state["error"], "bad_context")

    def test_poll_never_raises_and_publishes_offline(self):
        plugin = _plugin()
        with mock.patch.object(MOD, "kubectl_binary", return_value=None):
            asyncio.run(plugin.poll())
        self.assertEqual(plugin.published[-1]["status"], "offline")
        self.assertEqual(plugin.status(), "vitruvian_cluster.error_kubectl_missing")


class AlertmanagerTest(unittest.TestCase):
    def test_url_validation(self):
        ok = MOD.validate_alertmanager_url
        self.assertEqual(
            ok("http://alertmanager.lab:9093"),
            "http://alertmanager.lab:9093/api/v2/alerts",
        )
        self.assertEqual(
            ok("https://am.example.com/api/v2/alerts/"),
            "https://am.example.com/api/v2/alerts",
        )
        self.assertEqual(
            ok("http://10.0.0.7:9093/"), "http://10.0.0.7:9093/api/v2/alerts"
        )
        self.assertEqual(
            ok("http://127.0.0.1:9093"), "http://127.0.0.1:9093/api/v2/alerts"
        )
        for bad in (
            "",
            None,
            "ftp://am.lab",
            "file:///etc/passwd",
            "//am.lab",
            "http://",
            "http://169.254.169.254/latest/meta-data",
            "http://[fe80::1]/",
            "http://0.0.0.0:9093",
            "http://[::ffff:169.254.169.254]/",
            "http://224.0.0.1/",
            "http://user:pw@am.lab/",
            "http://am.lab/?x=1",
            "http://am.lab/#f",
            "http://am.lab/admin",
            "http://am.lab:99999",
            "http://bad host/",
        ):
            self.assertIsNone(ok(bad), bad)

    def test_dns_names_resolving_to_link_local_are_refused(self):
        with mock.patch.object(
            MOD.socket,
            "getaddrinfo",
            return_value=[(2, 1, 6, "", ("169.254.169.254", 80))],
        ):
            self.assertFalse(MOD._resolved_ok("am.evil.example", 80))
        with mock.patch.object(
            MOD.socket, "getaddrinfo", return_value=[(2, 1, 6, "", ("10.0.0.7", 80))]
        ):
            self.assertTrue(MOD._resolved_ok("am.lab", 80))
        with mock.patch.object(MOD.socket, "getaddrinfo", side_effect=OSError):
            self.assertFalse(MOD._resolved_ok("nx.invalid", 80))

    def _plugin_with_http(self, resp, url="http://am.lab:9093"):
        class _Ctx:
            async def __aenter__(self_inner):
                return resp

            async def __aexit__(self_inner, *a):
                return False

        seen = {}

        def get(u, **kw):
            seen.update(url=u, **kw)
            return _Ctx()

        plugin = _plugin(alertmanager_url=url)
        plugin.host = types.SimpleNamespace(http=types.SimpleNamespace(get=get))
        plugin.http = plugin.host.http
        return plugin, seen

    def test_alert_fetch_no_redirects_and_parsed(self):
        class _Content:
            async def read(self, _n):
                return json.dumps(ALERTS).encode()

        resp = types.SimpleNamespace(status=200, content=_Content())
        plugin, seen = self._plugin_with_http(resp)
        with mock.patch.object(MOD, "_resolved_ok", return_value=True):
            alerts = asyncio.run(plugin._alerts())
        self.assertEqual(alerts["firing"], 2)
        self.assertIs(seen["allow_redirects"], False)
        self.assertEqual(seen["url"], "http://am.lab:9093/api/v2/alerts")

    def test_alert_failures_are_contained(self):
        resp = types.SimpleNamespace(status=503, content=None)
        plugin, _ = self._plugin_with_http(resp)
        with mock.patch.object(MOD, "_resolved_ok", return_value=True):
            self.assertEqual(asyncio.run(plugin._alerts())["error"], "unreachable")
        plugin, _ = self._plugin_with_http(resp, url="http://169.254.169.254")
        self.assertEqual(asyncio.run(plugin._alerts())["error"], "bad_url")
        plugin, seen = self._plugin_with_http(resp, url="http://am.evil.example")
        with mock.patch.object(MOD, "_resolved_ok", return_value=False):
            self.assertEqual(asyncio.run(plugin._alerts())["error"], "bad_url")
        self.assertNotIn("url", seen)


class AccessTest(unittest.TestCase):
    def test_refresh_requires_admin_or_control_and_same_origin(self):
        plugin = _plugin()
        with mock.patch.object(MOD, "kubectl_binary", return_value=None):
            for role in ("admin", "control"):
                out = asyncio.run(plugin.refresh_route(_req(role=role)))
                self.assertEqual(out["data"], {"ok": False})
                out = asyncio.run(
                    plugin.refresh_route(
                        _req(role=role, origin="http://127.0.0.1:45286")
                    )
                )
                self.assertEqual(out["status"], 200)
            for bad in (
                _req(role="view"),
                _req(role=None),
                _req(role="other"),
                _req(origin="http://evil.example"),
                _req(role="view", origin="http://127.0.0.1:45286"),
            ):
                with self.assertRaises(Exception):
                    asyncio.run(plugin.refresh_route(bad))

    def test_redact_hides_private_detail_for_view_screens(self):
        plugin = _plugin()
        state = {
            "context": "homelab-prod",
            "reachable": True,
            "status": "degraded",
            "nodes": MOD.parse_nodes(NODES),
            "pods": MOD.parse_pods(PODS),
            "apps": MOD.parse_apps(APPS),
            "alerts": MOD.parse_alerts(ALERTS),
        }
        out = plugin.redact("vitruvian_cluster", state)
        blob = json.dumps(out)
        for secret in (
            "cp-1",
            "w-1",
            "10.0.0.5",
            "10.0.0.6",
            "secret-ns",
            "node cp-1 down",
            "homelab-prod",
            "crash",
            '"b"',
        ):
            self.assertNotIn(secret, blob)
        self.assertEqual(out["nodes"]["total"], 2)
        self.assertEqual(out["alerts"]["items"][0]["name"], "NodeDown")
        self.assertEqual(out["nodes"]["items"][0]["name"], "node-1")
        self.assertEqual(
            state["nodes"]["items"][0]["name"], "w-1"
        )  # original untouched
        self.assertEqual(plugin.redact("other", state), state)
        self.assertEqual(plugin.redact("vitruvian_cluster", None), None)


class MetadataTest(unittest.TestCase):
    def test_plugin_declares_opt_in_and_settings(self):
        cls = MOD.VitruvianCluster
        self.assertEqual(cls.id, "vitruvian_cluster")
        self.assertTrue(cls.opt_in)
        self.assertEqual(cls.category, "network")
        self.assertEqual(
            {f["key"] for f in cls.settings},
            {
                "kubeconfig_context",
                "argocd_namespace",
                "alertmanager_url",
                "kubectl_bin",
                "interval",
            },
        )
        self.assertEqual(cls.widgets[0]["type"], "vitruvian_cluster.health")

    def test_never_uses_a_shell(self):
        source = (_PLUGIN_DIR / "plugin.py").read_text("utf-8")
        self.assertNotIn("shell=True", source)
        self.assertNotIn("create_subprocess_shell", source)
        self.assertNotIn("os.system", source)

    def test_translation_keys_exist_in_en_and_fr(self):
        widget = (_PLUGIN_DIR / "widget.js").read_text("utf-8")
        plugin_py = (_PLUGIN_DIR / "plugin.py").read_text("utf-8")
        en = json.loads((_PLUGIN_DIR / "locales" / "en.json").read_text("utf-8"))
        fr = json.loads((_PLUGIN_DIR / "locales" / "fr.json").read_text("utf-8"))
        keys = set(
            re.findall(r'"(vitruvian_cluster\.[a-z0-9_]+)"', widget + "\n" + plugin_py)
        ) - {"vitruvian_cluster.health"}
        # keys built at runtime
        keys |= {
            f"vitruvian_cluster.status_{s}"
            for s in ("ok", "degraded", "down", "offline")
        }
        keys |= {
            f"vitruvian_cluster.error_{e}"
            for e in (
                "kubectl_missing",
                "timeout",
                "unreachable",
                "bad_output",
                "bad_context",
                "bad_namespace",
                "bad_url",
            )
        }
        self.assertTrue(keys)
        self.assertEqual(set(en), set(fr))
        for key in keys:
            self.assertIn(key, en, f"missing {key} in en.json")
            self.assertIn(key, fr, f"missing {key} in fr.json")
        for key in en:
            self.assertIn(key, keys, f"unused key {key}")


if __name__ == "__main__":
    unittest.main()
