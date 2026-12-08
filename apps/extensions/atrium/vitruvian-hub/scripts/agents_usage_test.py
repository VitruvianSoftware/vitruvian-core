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

"""Unit tests for Vitruvian Hub's Claude CLI and Antigravity agent usage readers."""

import asyncio
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import types
import unittest
from unittest import mock
import urllib.error

_UPSTREAM = Path(__file__).resolve().parent.parent / "upstream"
_AGENTS_DIR = _UPSTREAM / "plugins" / "agents"
_SERVER_DIR = _UPSTREAM / "server"


def _load_agents_modules():
    """Load plugins.agents.{vitruvian_usage,accounts,plugin} with minimal DashHub/aiohttp stubs."""
    saved = {name: sys.modules.get(name) for name in list(sys.modules)}

    if str(_SERVER_DIR) not in sys.path:
        sys.path.insert(0, str(_SERVER_DIR))

    aiohttp_web = types.ModuleType("aiohttp.web")
    aiohttp_web.HTTPForbidden = Exception
    aiohttp_web.HTTPBadRequest = Exception
    aiohttp_web.HTTPNotFound = Exception
    aiohttp_web.HTTPConflict = Exception
    aiohttp_web.HTTPUnsupportedMediaType = Exception
    aiohttp_web.json_response = lambda data, status=200, **_kw: {
        "status": status,
        "data": data,
    }
    aiohttp_mod = types.ModuleType("aiohttp")
    aiohttp_mod.web = aiohttp_web
    sys.modules["aiohttp"] = aiohttp_mod
    sys.modules["aiohttp.web"] = aiohttp_web

    dashhub_pkg = types.ModuleType("dashhub")
    dashhub_pkg.__path__ = [str(_SERVER_DIR / "dashhub")]
    dashhub_api = types.ModuleType("dashhub.api")

    class _Plugin:
        def __init__(self, host=None, folder=None):
            self.host = host
            self.folder = folder
            self.config = {}
            self.error = None

        def t(self, text, **_kw):
            return text

        def publish(self, state, part=None):
            pass

        def notify(self, *args, **kwargs):
            pass

        @property
        def data_dir(self):
            path = self.host.data / "plugins"
            path.mkdir(parents=True, exist_ok=True)
            return path

    dashhub_api.Plugin = _Plugin
    dashhub_api.field = lambda key, label, **extra: {
        "key": key,
        "label": label,
        **extra,
    }

    dashhub_paths = types.ModuleType("dashhub.paths")

    def _read_json(path, default=None):
        try:
            return json.loads(Path(path).read_text("utf-8"))
        except (OSError, ValueError):
            return default

    def _write_json(path, value):
        p = Path(path)
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(json.dumps(value), "utf-8")

    dashhub_paths.read_json = _read_json
    dashhub_paths.write_json = _write_json
    dashhub_paths.PLUGINS = _UPSTREAM / "plugins"
    dashhub_paths.DATA = Path(tempfile.gettempdir())

    dashhub_i18n = types.ModuleType("dashhub.i18n")
    dashhub_i18n.t = lambda text, *_a, **_kw: text

    dashhub_xdg = types.ModuleType("dashhub.xdg")
    dashhub_xdg.clean_env = lambda: dict(os.environ)

    sys.modules["dashhub"] = dashhub_pkg
    sys.modules["dashhub.api"] = dashhub_api
    sys.modules["dashhub.i18n"] = dashhub_i18n
    sys.modules["dashhub.paths"] = dashhub_paths
    sys.modules["dashhub.xdg"] = dashhub_xdg

    pkg_name = "agents_test_pkg"
    pkg = types.ModuleType(pkg_name)
    pkg.__path__ = [str(_AGENTS_DIR)]
    sys.modules[pkg_name] = pkg

    def _load(sub):
        spec = importlib.util.spec_from_file_location(
            f"{pkg_name}.{sub}", _AGENTS_DIR / f"{sub}.py"
        )
        mod = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = mod
        assert spec.loader is not None
        spec.loader.exec_module(mod)
        return mod

    try:
        vu = _load("vitruvian_usage")
        acc = _load("accounts")
        plg = _load("plugin")
        return vu, acc, plg
    finally:
        for name in list(sys.modules):
            if name not in saved and (
                name.startswith("aiohttp") or name.startswith("dashhub")
            ):
                sys.modules.pop(name, None)
        for name, mod in saved.items():
            if mod is not None:
                sys.modules[name] = mod


VU, ACCOUNTS, PLUGIN = _load_agents_modules()


class TestClaudeUsage(unittest.TestCase):
    def test_parse_claude_usage_standard_and_limits_array(self):
        payload = {
            "subscription_type": "max",
            "rate_limits_available": True,
            "rate_limits": {
                "five_hour": None,
                "seven_day": {
                    "utilization": 50,
                    "resets_at": "2026-12-10T06:00:00.428949+00:00",
                },
                "limits": [
                    {
                        "kind": "session",
                        "group": "session",
                        "percent": 17,
                        "resets_at": "2026-12-08T13:00:00Z",
                    },
                    {
                        "kind": "weekly_all",
                        "group": "weekly",
                        "percent": 49,
                        "resets_at": "2026-12-10T06:00:00Z",
                        "scope": None,
                    },
                ],
                "extra_usage": {
                    "is_enabled": True,
                    "utilization": 12.4,
                },
            },
        }
        parsed = VU.parse_claude_usage(payload)
        self.assertEqual(parsed["plan"], "max")
        self.assertEqual(parsed["seven_day"]["pct"], 50)
        self.assertGreater(parsed["seven_day"]["resets_at"], 0)
        self.assertEqual(parsed["five_hour"]["pct"], 17)
        self.assertEqual(parsed["spend_limit"]["pct"], 12)

    def test_parse_claude_usage_unavailable_raises_stale(self):
        with self.assertRaises(VU.UsageStale):
            VU.parse_claude_usage({"rate_limits_available": False, "rate_limits": {}})

    def test_claude_env_sanitizes_and_applies_settings(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            cfg = home / ".claude"
            cfg.mkdir()
            (cfg / "settings.json").write_text(
                json.dumps(
                    {
                        "env": {
                            "HTTPS_PROXY": "http://127.0.0.1:8888",
                            "DISABLE_TELEMETRY": True,
                        }
                    }
                ),
                "utf-8",
            )
            base = {
                "PATH": "/usr/bin",
                "CLAUDECODE": "1",
                "CLAUDE_API_KEY": "secret",
                "ANTHROPIC_API_KEY": "secret",
                "CLAUDE_CONFIG_DIR": str(cfg),
                "HOME": str(home),
            }
            env = VU.claude_env(base=base, home=home)
            self.assertNotIn("CLAUDECODE", env)
            self.assertNotIn("CLAUDE_API_KEY", env)
            self.assertNotIn("ANTHROPIC_API_KEY", env)
            self.assertEqual(env["CLAUDE_CONFIG_DIR"], str(cfg))
            self.assertEqual(env["DISABLE_AUTOUPDATER"], "1")
            self.assertEqual(env["HTTPS_PROXY"], "http://127.0.0.1:8888")
            self.assertEqual(env["DISABLE_TELEMETRY"], "true")

    def test_claude_cli_protocol_handshake_and_cleanup(self):
        responses = [
            json.dumps({"type": "system", "subtype": "boot"}) + "\n",
            json.dumps(
                {
                    "type": "control_response",
                    "response": {"request_id": "1", "subtype": "success"},
                }
            )
            + "\n",
            json.dumps(
                {
                    "type": "control_response",
                    "response": {
                        "request_id": "2",
                        "subtype": "success",
                        "response": {
                            "subscription_type": "max",
                            "rate_limits_available": True,
                            "rate_limits": {
                                "seven_day": {
                                    "utilization": 50,
                                    "resets_at": "2026-12-10T06:00:00Z",
                                }
                            },
                        },
                    },
                }
            )
            + "\n",
        ]

        class _Stdin(io.BytesIO):
            def __init__(self):
                super().__init__()
                self.captured = b""

            def close(self):
                self.captured = self.getvalue()
                super().close()

        class FakeProc:
            def __init__(self):
                self.stdin = _Stdin()
                self.stdout = io.BytesIO("".join(responses).encode("utf-8"))
                self.terminated = False
                self.killed = False
                self.returncode = None

            def poll(self):
                return self.returncode

            def terminate(self):
                self.terminated = True
                self.returncode = 0

            def kill(self):
                self.killed = True
                self.returncode = -9

            def wait(self, timeout=None):
                self.returncode = 0
                return 0

        fake = FakeProc()
        with mock.patch.object(VU.subprocess, "Popen", return_value=fake):
            usage = VU.claude_cli(executable="/usr/local/bin/claude", timeout=5)
        self.assertEqual(usage["seven_day"]["pct"], 50)
        self.assertEqual(usage["plan"], "max")
        self.assertTrue(fake.terminated)
        sent_lines = [
            json.loads(line)
            for line in fake.stdin.captured.decode("utf-8").splitlines()
        ]
        self.assertEqual(sent_lines[0]["request"]["subtype"], "initialize")
        self.assertEqual(sent_lines[1]["request"]["subtype"], "get_usage")

    def test_accounts_claude_falls_back_on_missing_or_expired_credentials(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            with mock.patch.dict(
                os.environ, {"CLAUDE_CONFIG_DIR": str(home / ".claude")}, clear=False
            ):
                with mock.patch.object(
                    VU,
                    "claude_cli",
                    return_value={"seven_day": {"pct": 50, "resets_at": 2000000000}},
                ) as cli:
                    res = ACCOUNTS.claude("2.1.0")
                    self.assertEqual(res["seven_day"]["pct"], 50)
                    cli.assert_called_once()

            cfg = home / ".claude"
            cfg.mkdir()
            (cfg / ".credentials.json").write_text(
                json.dumps(
                    {"claudeAiOauth": {"accessToken": "tok", "expiresAt": 1000}}
                ),
                "utf-8",
            )
            with mock.patch.dict(
                os.environ, {"CLAUDE_CONFIG_DIR": str(cfg)}, clear=False
            ):
                with mock.patch.object(
                    VU,
                    "claude_cli",
                    return_value={"seven_day": {"pct": 51, "resets_at": 2000000000}},
                ) as cli:
                    res = ACCOUNTS.claude("2.1.0")
                    self.assertEqual(res["seven_day"]["pct"], 51)
                    cli.assert_called_once()

    def test_accounts_claude_preserves_429_later(self):
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / ".claude"
            cfg.mkdir()
            (cfg / ".credentials.json").write_text(
                json.dumps(
                    {
                        "claudeAiOauth": {
                            "accessToken": "tok",
                            "expiresAt": 9999999999000,
                        }
                    }
                ),
                "utf-8",
            )
            err = urllib.error.HTTPError(
                "https://api.anthropic.com",
                429,
                "Too Many Requests",
                {"Retry-After": "1200"},
                None,
            )
            with mock.patch.dict(
                os.environ, {"CLAUDE_CONFIG_DIR": str(cfg)}, clear=False
            ):
                with mock.patch.object(
                    ACCOUNTS.urllib.request, "urlopen", side_effect=err
                ):
                    with self.assertRaises(ACCOUNTS.Later) as ctx:
                        ACCOUNTS.claude("2.1.0")
                    self.assertEqual(ctx.exception.seconds, 1200)


class TestAntigravityUsage(unittest.TestCase):
    def test_parse_antigravity_usage_with_noisy_output(self):
        payload = {
            "command": {
                "name": "usage",
                "data": {
                    "groups": [
                        {
                            "name": "Gemini Models",
                            "buckets": [
                                {
                                    "id": "gemini-weekly",
                                    "remaining_fraction": 0.7372,
                                    "reset_time": "2026-12-12T21:55:59Z",
                                },
                                {
                                    "id": "gemini-5h",
                                    "remaining_fraction": 0.8236,
                                    "reset_time": "2026-12-08T10:51:51Z",
                                },
                            ],
                        },
                        {
                            "name": "Claude and GPT models",
                            "buckets": [
                                {
                                    "id": "3p-weekly",
                                    "remaining_fraction": 0.9457,
                                    "reset_time": "2026-12-08T19:32:29Z",
                                },
                                {
                                    "id": "3p-5h",
                                    "remaining_fraction": 1.0,
                                    "reset_time": "1970-01-01T00:00:00Z",
                                },
                            ],
                        },
                    ]
                },
            }
        }
        noisy = "warning: starting helper...\n" + json.dumps(payload) + "\ntrailer line"
        parsed = VU.parse_antigravity_usage(noisy)
        self.assertEqual(parsed["gemini_seven_day"]["pct"], 26)
        self.assertGreater(parsed["gemini_seven_day"]["resets_at"], 0)
        self.assertEqual(parsed["gemini_five_hour"]["pct"], 18)
        self.assertEqual(parsed["claude_gpt_seven_day"]["pct"], 5)
        self.assertEqual(parsed["claude_gpt_five_hour"]["pct"], 0)
        self.assertEqual(parsed["claude_gpt_five_hour"]["resets_at"], 0)


class TestAgentsPluginIntegration(unittest.TestCase):
    def _make_plugin(self, data_dir):
        host = types.SimpleNamespace(data=data_dir, settings={"port": 45286})
        plugin = PLUGIN.Agents(host, _AGENTS_DIR)
        plugin.published = []
        plugin.publish = lambda state, part=None: plugin.published.append((part, state))
        return plugin

    def test_store_separation_and_legacy_migration(self):
        with tempfile.TemporaryDirectory() as tmp:
            data_dir = Path(tmp)
            plugins_dir = data_dir / "plugins"
            plugins_dir.mkdir(parents=True)
            cfg_file = plugins_dir / "agents.json"
            original_cfg = {
                "account_usage": True,
                "seven_day": {"pct": 43, "resets_at": 9999999999},
            }
            cfg_file.write_text(json.dumps(original_cfg), "utf-8")

            plugin = self._make_plugin(data_dir)
            asyncio.run(plugin.start())
            self.assertEqual(plugin.store, plugins_dir / "agents_usage.json")
            self.assertEqual(
                plugin.claude_usage, {"seven_day": {"pct": 43, "resets_at": 9999999999}}
            )

            plugin.claude_usage = {
                "seven_day": {"pct": 50, "resets_at": 9999999999},
                "stale": False,
            }
            PLUGIN.write_json(plugin.store, plugin.claude_usage)
            self.assertEqual(json.loads(cfg_file.read_text("utf-8")), original_cfg)

    def test_emit_filters_expired_and_zero_reset_windows(self):
        with tempfile.TemporaryDirectory() as tmp:
            plugin = self._make_plugin(Path(tmp))
            asyncio.run(plugin.start())
            future = 2000000000
            with mock.patch.object(PLUGIN.time, "time", return_value=1796718500):
                plugin.antigravity_usage = {
                    "gemini_five_hour": {"pct": 18, "resets_at": future},
                    "claude_gpt_five_hour": {"pct": 0, "resets_at": 0},
                    "expired": {"pct": 99, "resets_at": 100},
                }
                plugin._emit()
            main_state = [s for part, s in plugin.published if part is None][-1]
            self.assertEqual(
                main_state["antigravity"],
                {"gemini_five_hour": {"pct": 18, "resets_at": future}},
            )

    def test_accounts_and_cli_usage_paths(self):
        with tempfile.TemporaryDirectory() as tmp:
            plugin = self._make_plugin(Path(tmp))
            asyncio.run(plugin.start())
            future = 2000000000

            # account_usage=True uses _accounts and falls back to codex app-server on Stale
            plugin.config = {"account_usage": True, "codex": True}
            with (
                mock.patch.object(
                    PLUGIN.accounts,
                    "claude",
                    return_value={"seven_day": {"pct": 50, "resets_at": future}},
                ),
                mock.patch.object(
                    PLUGIN.accounts, "codex", side_effect=PLUGIN.accounts.Stale()
                ),
                mock.patch.object(
                    PLUGIN.accounts, "gemini", side_effect=PLUGIN.accounts.Stale()
                ),
                mock.patch.object(
                    PLUGIN.accounts,
                    "antigravity",
                    return_value={"gemini_weekly": {"pct": 26, "resets_at": future}},
                ),
                mock.patch.object(
                    PLUGIN.codex_app,
                    "executable",
                    return_value="/opt/homebrew/bin/codex",
                ),
                mock.patch.object(
                    plugin, "_codex_refresh", new=mock.AsyncMock()
                ) as codex_ref,
            ):
                asyncio.run(plugin._accounts())
                codex_ref.assert_awaited_once()
                self.assertEqual(plugin.claude_usage["seven_day"]["pct"], 50)
                self.assertEqual(plugin.antigravity_usage["gemini_weekly"]["pct"], 26)

            # account_usage=False skips _accounts and polls _cli_usage
            plugin2 = self._make_plugin(Path(tmp) / "p2")
            asyncio.run(plugin2.start())
            plugin2.config = {"account_usage": False, "codex": False}
            with (
                mock.patch.object(
                    PLUGIN.vitruvian_usage,
                    "find_claude",
                    return_value="/opt/homebrew/bin/claude",
                ),
                mock.patch.object(
                    PLUGIN.vitruvian_usage,
                    "find_agy",
                    return_value="/usr/local/bin/agy",
                ),
                mock.patch.object(
                    PLUGIN.vitruvian_usage,
                    "claude_cli",
                    return_value={"seven_day": {"pct": 52, "resets_at": future}},
                ),
                mock.patch.object(
                    PLUGIN.vitruvian_usage,
                    "antigravity_cli",
                    return_value={"gemini_five_hour": {"pct": 19, "resets_at": future}},
                ),
            ):
                asyncio.run(plugin2._cli_usage())
                self.assertEqual(plugin2.claude_usage["seven_day"]["pct"], 52)
                self.assertEqual(
                    plugin2.antigravity_usage["gemini_five_hour"]["pct"], 19
                )

    def test_widget_translation_keys_exist_in_en_and_fr(self):
        widget = (_AGENTS_DIR / "widget.js").read_text("utf-8")
        en = json.loads((_AGENTS_DIR / "locales" / "en.json").read_text("utf-8"))
        fr = json.loads((_AGENTS_DIR / "locales" / "fr.json").read_text("utf-8"))
        keys = set(re.findall(r'"(agents\.[a-z0-9_]+)"', widget)) - {
            "agents.sessions",
            "agents.usage",
        }
        self.assertTrue(keys)
        for key in keys:
            self.assertIn(key, en, f"missing {key} in en.json")
            self.assertIn(key, fr, f"missing {key} in fr.json")


if __name__ == "__main__":
    unittest.main()
