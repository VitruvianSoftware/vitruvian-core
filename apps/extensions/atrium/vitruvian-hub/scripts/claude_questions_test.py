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

"""Unit tests for Vitruvian Hub's Claude questions plugin (upstream/plugins/claude_questions).

aiohttp and DashHub's plugin API are stubbed, as in security_test.py, so the
plugin's own rules are tested without a server: who may answer, which helper
address is accepted, what a screen is sent, and what the answer route forwards.
"""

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
import unittest.mock

_UPSTREAM = Path(__file__).resolve().parent.parent / "upstream"
_PLUGIN = _UPSTREAM / "plugins" / "claude_questions" / "plugin.py"
_SCREEN_KEY = _UPSTREAM / "server" / "dashhub" / "screen_key.py"
_CAST = _UPSTREAM / "server" / "dashhub" / "cast.py"
# Keys are made from the Hub's admin token; the tests run with one set.
os.environ["VITRUVIAN_HUB_ADMIN_TOKEN"] = "test-admin-token"


def _load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class _HTTPError(Exception):
    status = 500

    def __init__(self, text=None, **_):
        super().__init__(text or type(self).__name__)
        self.text = text


def _http_error(name, status):
    return type(name, (_HTTPError,), {"status": status})


class _Response:
    def __init__(self, status=200, text="", content_type=None, body=None):
        self.status, self.text, self.content_type, self.body = (
            status,
            text,
            content_type,
            body,
        )


def _json_response(data, status=200):
    return _Response(
        status=status, text=json.dumps(data), content_type="application/json", body=data
    )


def _load_plugin():
    aiohttp = types.ModuleType("aiohttp")
    web = types.ModuleType("aiohttp.web")
    web.HTTPForbidden = _http_error("HTTPForbidden", 403)
    web.HTTPBadRequest = _http_error("HTTPBadRequest", 400)
    web.HTTPRequestEntityTooLarge = _http_error("HTTPRequestEntityTooLarge", 413)
    web.HTTPServiceUnavailable = _http_error("HTTPServiceUnavailable", 503)
    web.HTTPBadGateway = _http_error("HTTPBadGateway", 502)
    web.Response = _Response
    web.json_response = _json_response
    aiohttp.web = web
    aiohttp.ClientTimeout = lambda total=None: ("timeout", total)

    dashhub = types.ModuleType("dashhub")
    api = types.ModuleType("dashhub.api")

    class Plugin:
        def __init__(self, host, folder=None):
            self.host = host
            self.config = {}
            self.error = None
            self.refreshed = 0

        def t(self, key, **_):
            return key

        def refresh(self):
            self.refreshed += 1

        @property
        def storage(self):
            return self.host.storage

        @property
        def http(self):
            return self.host.http

    api.Plugin = Plugin
    api.field = lambda key, label, **extra: {"key": key, "label": label, **extra}
    dashhub.api = api
    # The real key module: what the plugin checks is what Hub casts.
    dashhub.screen_key = _load("dashhub.screen_key", _SCREEN_KEY)

    sys.modules.update(
        {
            "aiohttp": aiohttp,
            "aiohttp.web": web,
            "dashhub": dashhub,
            "dashhub.api": api,
            "dashhub.screen_key": dashhub.screen_key,
        }
    )
    spec = importlib.util.spec_from_file_location("claude_questions_plugin", _PLUGIN)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


cq = _load_plugin()


class _FakeReply:
    def __init__(self, status, body):
        self.status, self._body = status, body

    async def __aenter__(self):
        return self

    async def __aexit__(self, *_):
        return False

    async def text(self):
        return json.dumps(self._body)

    async def json(self):
        return self._body

    def raise_for_status(self):
        if self.status >= 400:
            raise RuntimeError(self.status)


class _FakeHttp:
    def __init__(self, status=200, body=None):
        self.status, self.body, self.calls = (
            status,
            body if body is not None else {},
            [],
        )

    def get(self, url, headers=None, timeout=None, params=None):
        self.calls.append(("GET", url, headers, params))
        return _FakeReply(self.status, self.body)

    def post(self, url, json=None, headers=None, timeout=None):
        self.calls.append(("POST", url, headers, json))
        return _FakeReply(self.status, self.body)


class _FakeRequest:
    def __init__(self, remote, body, settings=None, length=None, key=None):
        self.remote = remote
        self.headers = {"X-Vitruvian-Screen-Key": key} if key else {}
        self._body = body
        self.content_length = length
        self.app = {
            "settings": settings or {"casts": [], "clients": [], "others": "none"}
        }

    async def json(self):
        if isinstance(self._body, Exception):
            raise self._body
        return self._body


class _FakeStorage:
    def __init__(self):
        self.data = {}

    async def get(self, key, default=None):
        return json.loads(json.dumps(self.data.get(key, default)))

    async def set(self, key, value):
        self.data[key] = json.loads(json.dumps(value))


def _plugin(http=None, state=None, token="tok-123"):
    folder = tempfile.mkdtemp()
    token_file = Path(folder) / "token"
    token_file.write_text(token + "\n")
    host = types.SimpleNamespace(
        http=http or _FakeHttp(),
        state=state or {},
        data=Path(folder) / "a" / "b",
        storage=_FakeStorage(),
    )
    plugin = cq.ClaudeQuestions(host)
    _run(plugin.start())
    plugin.config = {"helper_url": "http://127.0.0.1:7499"}
    plugin._token_files = lambda: [token_file]
    return plugin


def _run(coro):
    return asyncio.run(coro)


ENTRY = {
    "id": "q-1",
    "kind": "choice",
    "project": "acme",
    "summary": "Which?",
    "expires_at": "x",
    "session_id": "secret-session",
    "a2ui": [{"version": "v0.9", "createSurface": {"surfaceId": "q-1"}}],
}


LAKE = "192.168.1.20"
CASTS = {
    "casts": [{"ip": LAKE, "name": "Lake Office display", "show": ""}],
    "clients": [],
    "others": "none",
}
TABLET_KEY = "ab" * 16


class MayAnswerTest(unittest.TestCase):
    def test_this_mac_may_answer(self):
        self.assertTrue(cq.may_answer({}, "127.0.0.1"))
        self.assertTrue(cq.may_answer({}, "::1"))

    def test_a_cast_display_with_its_key_must_also_be_paired(self):
        key = cq.screen_key.key(LAKE)
        self.assertFalse(cq.may_answer(CASTS, LAKE, key))
        self.assertTrue(cq.may_answer(CASTS, LAKE, key, {f"cast:{LAKE}": {}}))

    def test_a_paired_displays_address_alone_is_not_enough(self):
        # A device that gets the display's address (a DHCP lease handed on, or
        # a faked address) has no key.
        paired = {f"cast:{LAKE}": {}}
        self.assertFalse(cq.may_answer(CASTS, LAKE, None, paired))
        self.assertFalse(cq.may_answer(CASTS, LAKE, "0" * 32, paired))
        other = cq.screen_key.key("192.168.1.21")
        self.assertFalse(cq.may_answer(CASTS, LAKE, other, paired))

    def test_a_removed_display_loses_answering_even_paired_with_its_key(self):
        settings = {"casts": [], "clients": []}
        key = cq.screen_key.key(LAKE)
        self.assertFalse(cq.may_answer(settings, LAKE, key, {f"cast:{LAKE}": {}}))

    def test_another_screen_answers_with_its_own_key_once_paired(self):
        settings = {"casts": [], "clients": [], "others": "control"}
        self.assertFalse(cq.may_answer(settings, "192.168.1.40", TABLET_KEY))
        paired = {cq.token_hash(TABLET_KEY): {}}
        self.assertTrue(cq.may_answer(settings, "192.168.1.40", TABLET_KEY, paired))
        # A new DHCP address keeps the pairing: the key is the screen's own.
        self.assertTrue(cq.may_answer(settings, "192.168.1.41", TABLET_KEY, paired))
        for bad in ("AB" * 16, "ab" * 8, "zz" * 16, None, 7):
            self.assertFalse(cq.may_answer(settings, "192.168.1.40", bad, paired), bad)

    def test_the_blanket_others_grant_is_not_enough(self):
        settings = {"casts": [], "clients": [], "others": "control"}
        self.assertFalse(cq.may_answer(settings, "192.168.1.99"))
        self.assertFalse(cq.may_answer(settings, ""))


class IdentifyTest(unittest.TestCase):
    def test_a_display_is_named_by_hub_not_by_itself(self):
        self.assertEqual(
            cq.identify(CASTS, LAKE, cq.screen_key.key(LAKE)),
            (f"cast:{LAKE}", "cast", "Lake Office display"),
        )
        self.assertEqual(
            cq.identify(CASTS, "192.168.1.40", TABLET_KEY),
            (cq.token_hash(TABLET_KEY), "screen", "Screen at 192.168.1.40"),
        )
        self.assertIsNone(cq.identify(CASTS, LAKE, "nope"))
        self.assertIsNone(cq.identify(CASTS, LAKE, None))


class LoopbackUrlTest(unittest.TestCase):
    def test_loopback_addresses_are_kept(self):
        self.assertEqual(
            cq.loopback_url("http://127.0.0.1:7411"), "http://127.0.0.1:7411"
        )
        self.assertEqual(
            cq.loopback_url(" http://localhost:7411/ "), "http://localhost:7411"
        )
        self.assertEqual(cq.loopback_url("http://[::1]:7411"), "http://[::1]:7411")

    def test_anything_else_is_refused(self):
        for url in (
            "http://192.168.1.5:7411",
            "https://127.0.0.1:7411",
            "http://example.com:7411",
            "http://127.0.0.1:7411/v1",
            "http://user@127.0.0.1:7411",
            "http://127.0.0.1:7411?x=1",
            "ftp://127.0.0.1",
            "",
            "nonsense",
        ):
            self.assertIsNone(cq.loopback_url(url), url)


class ScreenEntryTest(unittest.TestCase):
    def test_keeps_what_a_screen_draws_and_drops_the_rest(self):
        out = cq.screen_entry(ENTRY)
        self.assertEqual(
            set(out), {"id", "kind", "project", "summary", "expires_at", "a2ui"}
        )
        self.assertNotIn("session_id", out)

    def test_malformed_entries_are_dropped(self):
        for bad in (
            None,
            "x",
            {**ENTRY, "kind": "other"},
            {**ENTRY, "id": 7},
            {**ENTRY, "a2ui": []},
            {**ENTRY, "a2ui": None},
        ):
            self.assertIsNone(cq.screen_entry(bad), bad)


class PollTest(unittest.TestCase):
    def test_reads_the_list_with_the_pairing_token(self):
        http = _FakeHttp(200, {"enabled": True, "pending": [ENTRY, {"kind": "junk"}]})
        plugin = _plugin(http)
        state = _run(plugin.poll())
        self.assertEqual(http.calls[0][1], "http://127.0.0.1:7499/v1/claude/questions")
        self.assertEqual(http.calls[0][2], {"Authorization": "Bearer tok-123"})
        self.assertEqual([q["id"] for q in state["pending"]], ["q-1"])
        self.assertTrue(state["available"])

    def test_a_refused_token_is_reported_not_raised(self):
        plugin = _plugin(_FakeHttp(401, {}))
        self.assertEqual(_run(plugin.poll()), {"available": False, "pending": []})
        self.assertEqual(plugin.reason, "claude_questions.token_refused")

    def test_no_token_means_not_set_up(self):
        plugin = _plugin()
        plugin._token_files = lambda: [Path("/nonexistent/token")]
        self.assertEqual(_run(plugin.poll()), {"available": False, "pending": []})
        self.assertEqual(plugin.reason, "claude_questions.not_paired")

    def test_a_non_loopback_helper_is_never_called(self):
        http = _FakeHttp(200, {"enabled": True, "pending": []})
        plugin = _plugin(http)
        plugin.config["helper_url"] = "http://192.168.1.5:7411"
        with self.assertRaises(RuntimeError):
            _run(plugin.poll())
        self.assertEqual(http.calls, [])


class RedactTest(unittest.TestCase):
    def test_a_view_only_screen_gets_a_count(self):
        plugin = _plugin()
        out = plugin.redact(
            "claude_questions", {"available": True, "pending": [cq.screen_entry(ENTRY)]}
        )
        self.assertEqual(
            out,
            {
                "available": True,
                "count": 1,
                "pending": [],
                "chime": "none",
                "chime_repeat": 0,
            },
        )


class AnswerTest(unittest.TestCase):
    BODY = {
        "id": "q-1",
        "action": {"name": "answer", "context": {"q0_picked": ["Tea"]}},
    }

    def test_forwards_only_id_name_and_context(self):
        http = _FakeHttp(200, {})
        plugin = _plugin(http)
        body = {
            **self.BODY,
            "extra": "dropped",
            "action": {**self.BODY["action"], "surfaceId": "x"},
        }
        reply = _run(plugin.answer(_FakeRequest("127.0.0.1", body)))
        self.assertEqual(reply.status, 200)
        method, url, headers, sent = http.calls[0]
        self.assertEqual(
            (method, url), ("POST", "http://127.0.0.1:7499/v1/claude/questions/answer")
        )
        self.assertEqual(headers, {"Authorization": "Bearer tok-123"})
        self.assertEqual(
            sent,
            {
                "id": "q-1",
                "action": {"name": "answer", "context": {"q0_picked": ["Tea"]}},
            },
        )
        self.assertEqual(plugin.refreshed, 1)

    def test_an_unnamed_lan_device_is_refused_before_the_helper(self):
        http = _FakeHttp(200, {})
        plugin = _plugin(http)
        settings = {"casts": [], "clients": [], "others": "control"}
        with self.assertRaises(_HTTPError) as caught:
            _run(plugin.answer(_FakeRequest("192.168.1.99", self.BODY, settings)))
        self.assertEqual(caught.exception.status, 403)
        self.assertEqual(http.calls, [])
        # A reason the screen can show, as JSON like the helper's own errors.
        self.assertEqual(
            json.loads(caught.exception.text), {"error": "claude_questions.not_allowed"}
        )

    def test_a_paired_display_answers_with_the_key_from_its_address(self):
        http = _FakeHttp(200, {"ok": True})
        plugin = _plugin(http)
        settings = {
            "casts": [{"ip": "192.168.1.20", "show": ""}],
            "clients": [],
            "others": "none",
        }
        key = cq.screen_key.key("192.168.1.20")
        with self.assertRaises(_HTTPError):  # not paired yet
            _run(
                plugin.answer(
                    _FakeRequest("192.168.1.20", self.BODY, settings, key=key)
                )
            )
        plugin.paired["cast:192.168.1.20"] = {}
        reply = _run(
            plugin.answer(_FakeRequest("192.168.1.20", self.BODY, settings, key=key))
        )
        self.assertEqual(reply.status, 200)
        self.assertEqual(len(http.calls), 1)
        with self.assertRaises(_HTTPError):
            _run(plugin.answer(_FakeRequest("192.168.1.20", self.BODY, settings)))
        self.assertEqual(len(http.calls), 1)

    def test_the_helpers_verdict_is_passed_on(self):
        for status in (400, 404):
            plugin = _plugin(_FakeHttp(status, {"error": "why"}))
            reply = _run(plugin.answer(_FakeRequest("127.0.0.1", self.BODY)))
            self.assertEqual(reply.status, status)
            self.assertEqual(json.loads(reply.text), {"error": "why"})

    def test_an_unexpected_helper_status_is_a_bad_gateway(self):
        plugin = _plugin(_FakeHttp(500, {}))
        with self.assertRaises(_HTTPError) as caught:
            _run(plugin.answer(_FakeRequest("127.0.0.1", self.BODY)))
        self.assertEqual(caught.exception.status, 502)

    def test_bad_bodies_are_refused(self):
        for body in (
            [],
            "x",
            {"id": 1, "action": {"name": "a"}},
            {"id": "q-1"},
            {"id": "q-1", "action": {"name": 3}},
            {"id": "q-1", "action": {"name": "a", "context": []}},
            ValueError("not json"),
        ):
            with self.assertRaises(_HTTPError) as caught:
                _run(_plugin().answer(_FakeRequest("127.0.0.1", body)))
            self.assertEqual(caught.exception.status, 400, body)

    def test_an_oversized_body_is_refused(self):
        with self.assertRaises(_HTTPError) as caught:
            _run(
                _plugin().answer(
                    _FakeRequest("127.0.0.1", self.BODY, length=cq.MAX_BODY + 1)
                )
            )
        self.assertEqual(caught.exception.status, 413)

    def test_open_link_is_refused_on_a_display(self):
        http = _FakeHttp(200, {"open_url": "https://login.example/"})
        state = {"claude_questions": {"pending": [{"id": "q-2", "kind": "link"}]}}
        plugin = _plugin(http, state)
        reply = _run(
            plugin.answer(
                _FakeRequest("127.0.0.1", {"id": "q-2", "action": {"name": "open"}})
            )
        )
        self.assertEqual(reply.status, 400)
        self.assertEqual(reply.body, {"error": "claude_questions.open_elsewhere"})
        self.assertEqual(http.calls, [])
        # Declining the same link goes through.
        reply = _run(
            plugin.answer(
                _FakeRequest("127.0.0.1", {"id": "q-2", "action": {"name": "decline"}})
            )
        )
        self.assertEqual(reply.status, 200)

    def test_no_token_is_service_unavailable(self):
        plugin = _plugin()
        plugin._token_files = lambda: []
        with self.assertRaises(_HTTPError) as caught:
            _run(plugin.answer(_FakeRequest("127.0.0.1", self.BODY)))
        self.assertEqual(caught.exception.status, 503)


class BusyTest(unittest.TestCase):
    def test_forwards_only_the_id_and_refreshes(self):
        http = _FakeHttp(200, {"expires_at": "later"})
        plugin = _plugin(http)
        reply = _run(plugin.busy(_FakeRequest("127.0.0.1", {"id": "q-3", "extra": 1})))
        self.assertEqual(reply.status, 200)
        method, url, headers, sent = http.calls[0]
        self.assertEqual(
            (method, url), ("POST", "http://127.0.0.1:7499/v1/claude/questions/busy")
        )
        self.assertEqual(headers, {"Authorization": "Bearer tok-123"})
        self.assertEqual(sent, {"id": "q-3"})
        self.assertEqual(plugin.refreshed, 1)

    def test_an_older_helper_is_a_quiet_404(self):
        plugin = _plugin(_FakeHttp(404, {"error": "not found"}))
        reply = _run(plugin.busy(_FakeRequest("127.0.0.1", {"id": "q-3"})))
        self.assertEqual(reply.status, 404)
        self.assertEqual(plugin.refreshed, 0)

    def test_the_same_access_rule_as_answering(self):
        http = _FakeHttp(200, {})
        settings = {"casts": [], "clients": [], "others": "control"}
        with self.assertRaises(_HTTPError) as caught:
            _run(
                _plugin(http).busy(
                    _FakeRequest("192.168.1.99", {"id": "q-3"}, settings)
                )
            )
        self.assertEqual(caught.exception.status, 403)
        self.assertEqual(http.calls, [])

    def test_bad_bodies_are_refused(self):
        for body in ({}, {"id": ""}, {"id": 4}, [], ValueError("not json")):
            with self.assertRaises(_HTTPError) as caught:
                _run(_plugin().busy(_FakeRequest("127.0.0.1", body)))
            self.assertEqual(caught.exception.status, 400, body)


class ChimeTest(unittest.TestCase):
    def poll(self, config):
        plugin = _plugin(_FakeHttp(200, {"enabled": True, "pending": []}))
        plugin.config.update(config)
        return _run(plugin.poll())

    def test_defaults_to_the_question_sound_once(self):
        state = self.poll({})
        self.assertEqual((state["chime"], state["chime_repeat"]), ("question", 0))

    def test_the_owners_choice_is_passed_on(self):
        state = self.poll({"chime": "doorbell", "chime_repeat": "30"})
        self.assertEqual((state["chime"], state["chime_repeat"]), ("doorbell", 30))

    def test_no_sound_and_unknown_values(self):
        self.assertEqual(self.poll({"chime": "none"})["chime"], "none")
        state = self.poll({"chime": "../evil", "chime_repeat": "7"})
        self.assertEqual((state["chime"], state["chime_repeat"]), ("none", 0))

    def test_a_view_only_screen_never_chimes(self):
        plugin = _plugin()
        out = plugin.redact(
            "claude_questions",
            {"available": True, "pending": [], "chime": "alarm", "chime_repeat": 15},
        )
        self.assertEqual((out["chime"], out["chime_repeat"]), ("none", 0))


def _fake_speaker(folder, code=0, stderr=""):
    """An executable that records its arguments, one per line, then exits `code`."""
    log = Path(folder) / "calls.log"
    tool = Path(folder) / "tool"
    tool.write_text(
        "#!/bin/sh\n"
        f"for a in \"$@\"; do printf '%s\\n' \"$a\" >> '{log}'; done\n"
        f"echo '@@end' >> '{log}'\n"
        f"printf '%s' '{stderr}' >&2\n"
        f"exit {code}\n"
    )
    tool.chmod(0o755)
    return tool, log


def _calls(log):
    """Each run of the fake speaker, as its list of arguments."""
    if not log.exists():
        return []
    runs, run = [], []
    for line in log.read_text().splitlines():
        if line == "@@end":
            runs.append(run)
            run = []
        else:
            run.append(line)
    return runs


class AnnounceTest(unittest.TestCase):
    """Saying "Claude has a question" on a Google display through Vitruvian Speaker."""

    def setUp(self):
        self.folder = tempfile.mkdtemp()

    def polls(self, plugin, *lists):
        async def go():
            for pending in lists:
                plugin.host.http.body = {"enabled": True, "pending": pending}
                await plugin.poll()
                if plugin._announcing:
                    await plugin._announcing

        _run(go())

    def plugin(self, code=0, stderr="", **config):
        tool, log = _fake_speaker(self.folder, code, stderr)
        plugin = _plugin(_FakeHttp(200, {}))
        plugin.config.update(config)
        plugin._speaker_tool = lambda: tool
        return plugin, log

    def test_off_until_a_display_is_named(self):
        plugin, log = self.plugin()
        self.polls(plugin, [ENTRY])
        self.assertEqual(_calls(log), [])
        self.assertIsNone(plugin.status())

    def test_announces_on_that_display_only_by_assistant_broadcast(self):
        plugin, log = self.plugin(announce_on="Lake Office display")
        self.polls(plugin, [ENTRY])
        self.assertEqual(
            _calls(log),
            [
                [
                    "--broadcast-cli",
                    "--home-only",
                    "-t",
                    "Lake Office display",
                    "--",
                    "claude_questions.announce_default",
                ]
            ],
        )

    def test_once_per_question_not_once_per_poll(self):
        plugin, log = self.plugin(announce_on="Lake")
        second = {**ENTRY, "id": "q-2"}
        self.polls(plugin, [ENTRY], [ENTRY], [ENTRY, second], [second], [])
        self.assertEqual(len(_calls(log)), 2)

    def test_several_new_questions_at_once_are_one_announcement(self):
        plugin, log = self.plugin(announce_on="Lake")
        self.polls(plugin, [ENTRY, {**ENTRY, "id": "q-2"}, {**ENTRY, "id": "q-3"}])
        self.assertEqual(len(_calls(log)), 1)

    def test_a_question_asked_again_after_it_went_is_announced_again(self):
        plugin, log = self.plugin(announce_on="Lake")
        self.polls(plugin, [ENTRY], [], [ENTRY])
        self.assertEqual(len(_calls(log)), 2)

    def test_the_owners_words_even_when_they_start_with_a_dash(self):
        plugin, log = self.plugin(
            announce_on="Lake", announce_text="  -Claude needs you  "
        )
        self.polls(plugin, [ENTRY])
        self.assertEqual(_calls(log)[0][-2:], ["--", "-Claude needs you"])

    def test_a_failure_is_shown_in_the_plugin_status(self):
        plugin, _ = self.plugin(
            code=1, stderr="Target 'Lake' not found.", announce_on="Lake"
        )
        self.polls(plugin, [ENTRY])
        self.assertEqual(plugin.status(), "claude_questions.speaker_failed")
        self.assertEqual(plugin.speaker_problem, "claude_questions.speaker_failed")

    def test_success_and_turning_it_off_clear_the_problem(self):
        plugin, _ = self.plugin(announce_on="Lake")
        plugin.speaker_problem = "old"
        self.polls(plugin, [ENTRY])
        self.assertIsNone(plugin.speaker_problem)
        plugin.speaker_problem = "old"
        plugin.config["announce_on"] = ""
        self.polls(plugin, [])
        self.assertIsNone(plugin.speaker_problem)

    def test_keeps_checking_with_no_screen_open_only_when_announcing(self):
        plugin, _ = self.plugin()
        self.assertFalse(plugin.always)
        plugin.config["announce_on"] = "Lake"
        self.assertTrue(plugin.always)

    def test_no_speaker_installed(self):
        plugin, _ = self.plugin(announce_on="Lake")
        plugin._speaker_tool = lambda: None
        self.polls(plugin, [ENTRY])
        self.assertEqual(plugin.status(), "claude_questions.speaker_missing")


class SpeakerToolTest(unittest.TestCase):
    def test_found_where_atrium_installs_it(self):
        root = Path(tempfile.mkdtemp())
        tool = root / "Tools" / "dev.vitruvian.speaker" / "bin" / "tool"
        tool.parent.mkdir(parents=True)
        tool.write_text("#!/bin/sh\n")
        host = types.SimpleNamespace(
            http=None,
            state={},
            data=root / "ToolData" / "dev.vitruvian.hub" / "dashhub",
        )
        plugin = cq.ClaudeQuestions(host)
        self.assertIsNone(plugin._speaker_tool())  # not executable yet
        tool.chmod(0o755)
        self.assertEqual(plugin._speaker_tool(), tool)


class ScreenKeyTest(unittest.TestCase):
    sk = cq.screen_key

    def test_one_key_per_display_and_only_with_an_admin_token(self):
        a, b = self.sk.key("192.168.1.20"), self.sk.key("192.168.1.21")
        self.assertEqual(len(a), 32)
        self.assertNotEqual(a, b)
        self.assertEqual(a, self.sk.key("192.168.1.20"))
        self.assertNotIn("test-admin-token", a)
        with unittest.mock.patch.dict(
            os.environ, {"VITRUVIAN_HUB_ADMIN_TOKEN": "other"}
        ):
            self.assertNotEqual(
                self.sk.key("192.168.1.20"), a
            )  # a new Atrium start, new keys
        with unittest.mock.patch.dict(os.environ, {"VITRUVIAN_HUB_ADMIN_TOKEN": ""}):
            self.assertEqual(self.sk.key("192.168.1.20"), "")
            self.assertFalse(self.sk.valid("192.168.1.20", ""))

    def test_valid(self):
        ip = "192.168.1.20"
        self.assertTrue(self.sk.valid(ip, self.sk.key(ip)))
        for bad in (
            None,
            "",
            "x",
            self.sk.key("192.168.1.21"),
            self.sk.key(ip).upper(),
            7,
        ):
            self.assertFalse(self.sk.valid(ip, bad), bad)

    def test_a_page_without_its_key_is_marked_so_hub_recasts_it(self):
        ip = "192.168.1.20"
        self.assertEqual(
            self.sk.mark(ip, {"k": self.sk.key(ip)}, "profile:p1"), "profile:p1"
        )
        self.assertEqual(self.sk.mark(ip, {}, "profile:p1"), "profile:p1#unkeyed")
        self.assertEqual(self.sk.mark(ip, {"k": "old"}, ""), "#unkeyed")
        with unittest.mock.patch.dict(os.environ, {"VITRUVIAN_HUB_ADMIN_TOKEN": ""}):
            self.assertEqual(
                self.sk.mark(ip, {}, "profile:p1"), "profile:p1"
            )  # plain DashHub


class CastUrlTest(unittest.TestCase):
    """DashHub's cast_url (patch 007): the key rides along, and nothing else changes."""

    @classmethod
    def setUpClass(cls):
        chromecast = types.ModuleType("pychromecast")
        config = types.ModuleType("pychromecast.config")
        config.APP_BACKDROP = "backdrop"
        dashcast = types.ModuleType("pychromecast.controllers.dashcast")
        dashcast.DashCastController = object
        discovery = types.ModuleType("pychromecast.discovery")
        discovery.discover_chromecasts = lambda **_: ([], None)
        chromecast.config = config
        sys.modules.update(
            {
                "pychromecast": chromecast,
                "pychromecast.config": config,
                "pychromecast.controllers": types.ModuleType(
                    "pychromecast.controllers"
                ),
                "pychromecast.controllers.dashcast": dashcast,
                "pychromecast.discovery": discovery,
            }
        )
        cls.cast = _load("dashhub_cast_under_test", _CAST)

    def test_without_a_key_it_is_dashhubs_url(self):
        hub = "http://192.168.86.23:8799/"
        self.assertEqual(self.cast.cast_url(hub, ""), hub)
        self.assertEqual(self.cast.cast_url(hub, "profile:p1"), hub + "?profile=p1")
        self.assertEqual(self.cast.cast_url(hub, "pages:a,b"), hub + "?pages=a,b")

    def test_the_key_is_added(self):
        hub = "http://192.168.86.23:8799/"
        self.assertEqual(self.cast.cast_url(hub, "", "abc"), hub + "?k=abc")
        self.assertEqual(
            self.cast.cast_url(hub, "pages:a,b", "abc"), hub + "?pages=a,b&k=abc"
        )

    def test_what_a_page_shows_ignores_the_key(self):
        self.assertEqual(self.cast.shown({"profile": "p1", "k": "abc"}), "profile:p1")


class _Helper:
    """A fake Remote helper for pairing: answers by path, records every call."""

    def __init__(self, pair_status=200, decision="pending"):
        self.pair_status, self.decision, self.calls = pair_status, decision, []

    def _reply(self, method, url, body):
        path = url.split("127.0.0.1:7499", 1)[-1]
        self.calls.append((method, path, body))
        if path == "/v1/claude/questions":
            return _FakeReply(200, {"enabled": True, "pending": []})
        if path == "/v1/hub/pair" and method == "POST":
            return _FakeReply(self.pair_status, {"id": "q-9", "expires_at": "x"})
        if path == "/v1/hub/pair":
            return _FakeReply(200, {"decision": self.decision})
        return _FakeReply(200, {})

    def get(self, url, headers=None, timeout=None, params=None):
        return self._reply("GET", url, params)

    def post(self, url, json=None, headers=None, timeout=None):
        return self._reply("POST", url, json)


class _OwnerRequest(_FakeRequest):
    def __init__(self, body=None, remote="127.0.0.1", bearer="test-admin-token"):
        super().__init__(remote, body if body is not None else {}, CASTS)
        if bearer is not None:
            self.headers["Authorization"] = f"Bearer {bearer}"


class PairingTest(unittest.TestCase):
    def setUp(self):
        self.helper = _Helper()
        self.plugin = _plugin(self.helper)

    def request(self, remote=LAKE, key=None):
        key = cq.screen_key.key(LAKE) if key is None else key
        return _run(self.plugin.pair_request(_FakeRequest(remote, {}, CASTS, key=key)))

    def ask(self, remote=LAKE, key=None):
        return json.loads(self.request(remote, key).text)

    def status(self, remote=LAKE, key=None):
        key = cq.screen_key.key(LAKE) if key is None else key
        req = _FakeRequest(remote, {}, CASTS, key=key)
        return json.loads(_run(self.plugin.pair_status(req)).text)

    def screens(self):
        return json.loads(_run(self.plugin.screens(_OwnerRequest())).text)

    def decide(self, allow):
        pid = self.screens()["pending"][0]["id"]
        _run(self.plugin.screens_answer(_OwnerRequest({"id": pid, "allow": allow})))

    def test_a_screen_gets_a_six_digit_code_and_the_phone_is_asked(self):
        out = self.ask()
        self.assertFalse(out["paired"])
        code = out["pending"]["code"]
        self.assertRegex(code, r"^\d{6}$")
        asked = (
            "POST",
            "/v1/hub/pair",
            {"screen": "Lake Office display", "code": code},
        )
        self.assertIn(asked, self.helper.calls)
        self.assertEqual(self.screens()["pending"][0]["code"], code)

    def test_asking_twice_keeps_the_same_code(self):
        self.assertEqual(self.ask()["pending"]["code"], self.ask()["pending"]["code"])
        self.assertEqual(len(self.screens()["pending"]), 1)

    def test_allowed_on_the_mac_it_is_paired_and_the_phone_card_goes(self):
        self.ask()
        self.decide(True)
        self.assertTrue(self.status()["paired"])
        self.assertIn(("POST", "/v1/hub/pair/cancel", {"id": "q-9"}), self.helper.calls)
        # Kept across restarts.
        self.assertIn(f"cast:{LAKE}", _run(self.plugin.storage.get("paired")))
        self.assertEqual(self.screens()["paired"][0]["screen"], "Lake Office display")

    def test_refused_on_the_mac_the_screen_is_told(self):
        self.ask()
        self.decide(False)
        st = self.status()
        self.assertEqual(
            (st["paired"], st["denied"], st["pending"]), (False, True, None)
        )

    def test_allowed_on_the_phone(self):
        self.ask()
        self.helper.decision = "allow"
        _run(self.plugin.poll())
        self.assertTrue(self.status()["paired"])
        self.assertEqual(self.screens()["pending"], [])

    def test_refused_on_the_phone(self):
        self.ask()
        self.helper.decision = "deny"
        _run(self.plugin.poll())
        self.assertTrue(self.status()["denied"])

    def test_without_a_new_enough_helper_the_mac_still_can(self):
        self.helper.pair_status = 404
        self.ask()
        self.decide(True)
        self.assertTrue(self.status()["paired"])

    def test_the_code_runs_out(self):
        self.ask()
        for p in self.plugin.pairing.values():
            p["expires"] = 0
        self.assertIsNone(self.status()["pending"])
        self.assertEqual(self.screens()["pending"], [])

    def test_only_a_few_screens_may_wait(self):
        for i in range(cq.PAIR_MAX):
            self.ask(remote=f"192.168.1.{50 + i}", key=f"{i:02x}" * 16)
        self.assertEqual(self.request(remote="192.168.1.99", key="ee" * 16).status, 429)

    def test_a_screen_without_a_usable_key_cant_ask(self):
        self.assertEqual(self.request(remote="192.168.1.40", key="nope").status, 400)

    def test_this_mac_is_always_paired(self):
        reply = _run(self.plugin.pair_status(_FakeRequest("127.0.0.1", {}, CASTS)))
        self.assertTrue(json.loads(reply.text)["paired"])

    def test_only_atrium_on_this_mac_decides(self):
        self.ask()
        pid = next(iter(self.plugin.pairing))
        for req in (
            _OwnerRequest({"id": pid, "allow": True}, bearer=None),
            _OwnerRequest({"id": pid, "allow": True}, bearer="wrong"),
            _OwnerRequest({"id": pid, "allow": True}, remote=LAKE),
        ):
            with self.assertRaises(_HTTPError) as caught:
                _run(self.plugin.screens_answer(req))
            self.assertEqual(caught.exception.status, 403)
        with unittest.mock.patch.dict(os.environ, {"VITRUVIAN_HUB_ADMIN_TOKEN": ""}):
            with self.assertRaises(_HTTPError):
                _run(self.plugin.screens(_OwnerRequest(bearer="")))
        self.assertFalse(self.status()["paired"])

    def test_forget_and_removed_displays(self):
        self.plugin.paired = {
            f"cast:{LAKE}": {"screen": "Lake"},
            cq.token_hash(TABLET_KEY): {"screen": "Tablet"},
            "cast:192.168.1.21": {"screen": "Gone"},
        }
        ids = [p["id"] for p in self.screens()["paired"]]
        self.assertNotIn("cast:192.168.1.21", ids)  # no longer a registered display
        _run(self.plugin.screens_forget(_OwnerRequest({"id": f"cast:{LAKE}"})))
        self.assertFalse(self.status()["paired"])

    def test_the_phones_pair_card_never_reaches_a_screen(self):
        self.assertIsNone(cq.screen_entry({**ENTRY, "kind": "pair"}))


class TokenFilesTest(unittest.TestCase):
    def test_atrium_token_is_looked_for_next_to_hubs_data(self):
        host = types.SimpleNamespace(
            http=None, state={}, data=Path("/T/ToolData/dev.vitruvian.hub/dashhub")
        )
        plugin = cq.ClaudeQuestions(host)
        files = plugin._token_files()
        self.assertEqual(
            files[0], Path("/T/ToolData/dev.vitruvian.remote/config/token")
        )
        self.assertTrue(str(files[1]).endswith(".config/vitruvian-remote-agent/token"))


class _StreamContent:
    def __init__(self, chunks):
        self._lines = list(chunks)

    async def readline(self):
        if not self._lines:
            return b""
        item = self._lines.pop(0)
        if callable(item):
            item = await item()
        return item


class _StreamReply:
    def __init__(self, status=200, lines=None, body=None):
        self.status = status
        self.content = _StreamContent(lines or [])
        self._body = body if body is not None else {}

    async def __aenter__(self):
        return self

    async def __aexit__(self, *_):
        return False

    async def json(self):
        return self._body

    def raise_for_status(self):
        if self.status >= 400:
            raise RuntimeError(self.status)


class _RoutedHttp:
    def __init__(self):
        self.calls = []
        self.stream_replies = []
        self.poll_body = {"enabled": True, "pending": []}
        self.poll_status = 200

    def get(self, url, headers=None, timeout=None, params=None):
        self.calls.append(("GET", url, headers, params))
        if url.endswith("/v1/claude/ag-ui/stream"):
            if self.stream_replies:
                return self.stream_replies.pop(0)
            return _StreamReply(404)
        return _FakeReply(self.poll_status, self.poll_body)


def _sse_lines(event_name, payload):
    raw = json.dumps(payload) if not isinstance(payload, str) else payload
    return [
        f"event: {event_name}\n".encode(),
        f"data: {raw}\n".encode(),
        b"\n",
    ]


class AgUiSseParserTest(unittest.TestCase):
    def test_parses_events_comments_pings_and_crlf(self):
        parser = cq.SseParser()
        lines = [
            ": keepalive comment\r\n",
            "event: message\r\n",
            'data: {"type":"RUN_STARTED"}\r\n',
            "\r\n",
            "event: ping\n",
            "data: {}\n",
            "\n",
            "data: line1\n",
            "data: line2\n",
            "\n",
        ]
        events = [ev for line in lines if (ev := parser.feed(line)) is not None]
        self.assertEqual(
            events,
            [
                ("message", '{"type":"RUN_STARTED"}'),
                ("ping", "{}"),
                ("message", "line1\nline2"),
            ],
        )


class AgUiStreamSubscriberTest(unittest.TestCase):
    def _plugin_with_state(self, http):
        plugin = _plugin(http)
        published = []
        plugin.host.clients = {object()}
        plugin.host.set_state = lambda k, v: (
            plugin.host.state.__setitem__(k, v),
            published.append((k, v)),
        )
        return plugin, published

    def test_live_sse_events_update_hub_state_and_fallback_on_disconnect(self):
        q2 = {**ENTRY, "id": "q-2", "summary": "Approve?"}
        updated_a2ui = [
            {
                "version": "v0.9",
                "createSurface": {
                    "surfaceId": "q-2",
                    "catalogId": "https://vitruviansoftware.dev/a2ui/catalog/v1",
                },
            },
            {
                "version": "v0.9",
                "updateComponents": {
                    "surfaceId": "q-2",
                    "components": [
                        {
                            "id": "root",
                            "component": "VStatus",
                            "signal": "ok",
                            "text": "Ready",
                        }
                    ],
                },
            },
        ]
        sse_chunks = (
            _sse_lines(
                "message",
                {
                    "type": "RUN_STARTED",
                    "protocolVersion": "0.1",
                    "threadId": "claude-questions",
                    "runId": "r-1",
                },
            )
            + _sse_lines(
                "message",
                {
                    "type": "STATE_SNAPSHOT",
                    "snapshot": {
                        "enabled": True,
                        "forms": True,
                        "wait_seconds": 30,
                        "pending": [ENTRY],
                    },
                },
            )
            + _sse_lines("ping", {})
            + _sse_lines(
                "message",
                {"type": "CUSTOM", "name": "vitruvian.question.added", "value": q2},
            )
            + _sse_lines(
                "message",
                {
                    "type": "CUSTOM",
                    "name": "vitruvian.a2ui.surface",
                    "value": {
                        "version": "v0.9",
                        "surfaceId": "q-2",
                        "messages": updated_a2ui,
                    },
                },
            )
            + _sse_lines(
                "message",
                {
                    "type": "CUSTOM",
                    "name": "vitruvian.question.settled",
                    "value": {"id": "q-1", "kind": "choice"},
                },
            )
        )
        http = _RoutedHttp()
        http.stream_replies.append(_StreamReply(200, sse_chunks))
        plugin, published = self._plugin_with_state(http)

        outcome = _run(plugin.consume_ag_ui_stream("tok-123"))
        self.assertEqual(outcome, "disconnected")
        self.assertEqual(
            http.calls[0][1], "http://127.0.0.1:7499/v1/claude/ag-ui/stream"
        )
        self.assertEqual(http.calls[0][2], {"Authorization": "Bearer tok-123"})

        # Verify each live state push: snapshot([q-1]), added([q-1, q-2]), surface update(q-2), settled([q-2]).
        self.assertEqual(len(published), 4)
        self.assertEqual([q["id"] for q in published[0][1]["pending"]], ["q-1"])
        self.assertEqual([q["id"] for q in published[1][1]["pending"]], ["q-1", "q-2"])
        self.assertEqual(published[2][1]["pending"][1]["a2ui"], updated_a2ui)
        self.assertEqual([q["id"] for q in published[3][1]["pending"]], ["q-2"])
        # After disconnect, stream state resets so polling takes over cleanly.
        self.assertFalse(plugin._stream_connected)

    def test_404_on_stream_falls_back_seamlessly_to_polling(self):
        http = _RoutedHttp()
        http.stream_replies.append(_StreamReply(404))
        http.poll_body = {"enabled": True, "pending": [ENTRY]}
        plugin, _ = self._plugin_with_state(http)

        outcome = _run(plugin.consume_ag_ui_stream("tok-123"))
        self.assertEqual(outcome, "unsupported")
        self.assertIsNone(plugin.reason)
        self.assertFalse(plugin._stream_connected)

        # Prevent poll() from spawning another stream task immediately after 404.
        plugin._stream_retry_at = 1e18
        polled = _run(plugin.poll())
        self.assertTrue(polled["available"])
        self.assertEqual([q["id"] for q in polled["pending"]], ["q-1"])
        self.assertEqual(http.calls[-1][1], "http://127.0.0.1:7499/v1/claude/questions")

    def test_stream_401_marks_token_refused(self):
        http = _RoutedHttp()
        http.stream_replies.append(_StreamReply(401))
        plugin, published = self._plugin_with_state(http)

        outcome = _run(plugin.consume_ag_ui_stream("tok-123"))
        self.assertEqual(outcome, "auth_error")
        self.assertEqual(plugin.reason, "claude_questions.token_refused")
        self.assertEqual(published[-1][1], {"available": False, "pending": []})

    def test_non_loopback_helper_is_never_called_for_ag_ui_stream(self):
        http = _RoutedHttp()
        plugin, _ = self._plugin_with_state(http)
        plugin.config["helper_url"] = "http://192.168.1.50:7411"
        with self.assertRaises(RuntimeError):
            _run(plugin.consume_ag_ui_stream("tok-123"))
        self.assertEqual(http.calls, [])

    def test_poll_skips_http_questions_while_live_stream_is_connected_then_falls_back(
        self,
    ):
        gate = asyncio.Event()

        async def wait_eof():
            await gate.wait()
            return b""

        http = _RoutedHttp()
        http.stream_replies.append(
            _StreamReply(
                200,
                _sse_lines("message", {"type": "RUN_STARTED", "protocolVersion": "0.1"})
                + _sse_lines(
                    "message",
                    {
                        "type": "STATE_SNAPSHOT",
                        "snapshot": {"enabled": True, "pending": [ENTRY]},
                    },
                )
                + [wait_eof],
            )
        )
        http.poll_body = {"enabled": True, "pending": [{**ENTRY, "id": "q-polled"}]}
        plugin, _ = self._plugin_with_state(http)

        async def scenario():
            task = asyncio.create_task(plugin.consume_ag_ui_stream("tok-123"))
            plugin._stream_task = task
            await asyncio.sleep(0.02)
            # While SSE is connected and has snapshot, poll() serves SSE state without calling /v1/claude/questions.
            s1 = await plugin.poll()
            self.assertEqual([q["id"] for q in s1["pending"]], ["q-1"])
            self.assertEqual(len(http.calls), 1)
            self.assertEqual(
                http.calls[0][1], "http://127.0.0.1:7499/v1/claude/ag-ui/stream"
            )

            # Disconnect the SSE stream -> poll() immediately falls back to /v1/claude/questions.
            gate.set()
            await task
            plugin._stream_retry_at = 1e18
            s2 = await plugin.poll()
            self.assertEqual([q["id"] for q in s2["pending"]], ["q-polled"])
            self.assertEqual(
                http.calls[-1][1], "http://127.0.0.1:7499/v1/claude/questions"
            )

        _run(scenario())

    def test_malformed_and_unknown_sse_events_are_ignored_safely(self):
        plugin, published = self._plugin_with_state(_RoutedHttp())
        self.assertFalse(plugin.handle_ag_ui_event("ping", "{}"))
        self.assertFalse(plugin.handle_ag_ui_event("message", "not-json"))
        self.assertFalse(
            plugin.handle_ag_ui_event(
                "message",
                '{"type":"CUSTOM","name":"vitruvian.question.added","value":{"id":"x","kind":"pair"}}',
            )
        )
        self.assertFalse(
            plugin.handle_ag_ui_event(
                "message",
                '{"type":"CUSTOM","name":"vitruvian.question.settled","value":{"id":"missing"}}',
            )
        )
        self.assertEqual(published, [])


class TrustCatalogWidgetTest(unittest.TestCase):
    _WIDGET_JS = _UPSTREAM / "plugins" / "claude_questions" / "widget.js"
    _WIDGET_CSS = _UPSTREAM / "plugins" / "claude_questions" / "widget.css"

    def test_widget_uses_safe_dom_with_zero_inner_html(self):
        js = self._WIDGET_JS.read_text(encoding="utf-8")
        self.assertIsNone(re.search(r"\binnerHTML\b", js))
        self.assertIsNone(re.search(r"\bouterHTML\b", js))
        self.assertIsNone(re.search(r"\binsertAdjacentHTML\b", js))
        self.assertIn("createElement", js)
        self.assertIn("textContent", js)
        self.assertIn("https://vitruviansoftware.dev/a2ui/catalog/v1", js)

    def test_widget_supports_basic_and_trust_catalogs_and_fails_closed(self):
        js = self._WIDGET_JS.read_text(encoding="utf-8")
        css = self._WIDGET_CSS.read_text(encoding="utf-8")
        for basic_comp in (
            "Text",
            "Column",
            "Row",
            "Card",
            "Divider",
            "Button",
            "TextField",
            "CheckBox",
            "ChoicePicker",
        ):
            self.assertIn(f'case "{basic_comp}"', js)
        for trust_comp in (
            "VColumn",
            "VRow",
            "VCard",
            "VText",
            "VStatus",
            "VMetric",
            "VMeter",
            "VSegBar",
            "VTag",
            "VBanner",
            "VKeyValue",
            "VCode",
            "VTerminal",
            "VActionRow",
        ):
            self.assertIn(trust_comp, js)
        self.assertIn("Unsupported A2UI component type", js)
        self.assertIn("Unsupported A2UI catalog", js)
        self.assertIn("NEEDS_SECOND_TAP", js)
        self.assertIn("confirmTap", js)
        for css_cls in (
            ".cq-v-status",
            ".cq-v-metric",
            ".cq-v-meter",
            ".cq-v-segbar",
            ".cq-v-tag",
            ".cq-v-banner",
            ".cq-v-kv",
            ".cq-v-code",
            ".cq-v-term",
            ".cq-v-action-row",
        ):
            self.assertIn(css_cls, css)


if __name__ == "__main__":
    unittest.main()
