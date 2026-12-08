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

"""Claude Code's questions on a Cast display, from the Vitruvian Remote Mac helper.

Vitruvian Hub only: not part of upstream DashHub (see local-changes.tsv).

The Remote helper (vitruvian-remote-agent) already turns every Claude Code question
into an A2UI v0.9 screen for the phone. This plugin reads the same list and posts
the same answers, so a display, the phone and the Mac all answer one question and
whichever is first wins. It never installs a Claude Code hook of its own: the
helper's is the only one, which is why DashHub's agents plugin stays off.

Two boundaries:

* Hub -> helper: loopback only, with the helper's pairing token read from its
  config dir on this Mac. The token stays in this process; no screen sees it.
* Screen -> Hub: answering is allowed only from this Mac or from a screen the
  owner paired. Pairing works like signing a TV in to a streaming service: the
  screen shows a six-digit code, and the owner allows it on the phone (through
  the Remote helper, API v1.20) or in Atrium's Vitruvian Hub panel on the Mac.
  A paired Cast display is known by its address plus its display key
  (dashhub/screen_key.py, given to it in the address Hub casts), so it stays
  paired across recasts; any other screen (a tablet, a laptop) by a random key
  it keeps in its browser. An address alone is never enough: not the blanket
  "every other device" setting, not a client set to "control", and not a
  display's address without its key. Approving a Claude tool call is not a
  dashboard tap.
"""

import asyncio
import hashlib
import hmac
import ipaddress
import json
import os
import pathlib
import re
import secrets
import time
from datetime import datetime, timezone
from urllib.parse import urlsplit

from aiohttp import ClientTimeout, web

from dashhub import screen_key
from dashhub.api import Plugin, field

DEFAULT_HELPER = "http://127.0.0.1:7411"
# Where the helper keeps its pairing token. Under Atrium both tools live in the
# same ToolData folder (Hub's DashHub data is ToolData/dev.vitruvian.hub/dashhub);
# a helper started by hand without --config-dir uses ~/.config.
ATRIUM_TOKEN = pathlib.Path("dev.vitruvian.remote") / "config" / "token"
HOME_TOKEN = "~/.config/vitruvian-remote-agent/token"
LOOPBACK = {"127.0.0.1", "::1"}
KINDS = {"permission", "choice", "plan", "form", "link"}
TIMEOUT = ClientTimeout(total=5)
# DashHub's built-in sounds (server/dashhub/builtin/sound.py), played on the
# display by window.DashHub.sound; labelled with DashHub's own strings.
SOUNDS = ("chime", "ding", "pop", "bubbles", "glass", "message", "kalimba", "marimba", "soft", "tap", "knock",
          "doorbell", "question", "nudge", "success", "complete", "levelup", "error", "beep", "alert", "timer",
          "alarm", "whoosh")
DEFAULT_CHIME = "question"
REPEATS = ("0", "15", "30", "60")
MAX_BODY = 64 * 1024
# Vitruvian Speaker's tool, installed by Atrium beside ToolData. Page audio is
# silent on a Nest Hub (docs/claude-questions.md), so to be heard there the
# plugin asks Speaker for a Google Assistant broadcast, which plays over the
# dashboard without closing it.
SPEAKER_TOOL = pathlib.Path("Tools") / "dev.vitruvian.speaker" / "bin" / "tool"
SPEAKER_TIMEOUT = 90
# Pairing a screen: how long its code lasts, how many may wait at once, and how
# long a screen can still learn it was refused.
PAIR_TTL = 120
PAIR_MAX = 4
DECIDED_KEEP = 300
# A screen's own key (not a Cast display's): random hex it keeps in its browser.
SCREEN_TOKEN = re.compile(r"[0-9a-f]{32,64}")


def loopback_url(url):
    """The helper URL if it is plain http on a loopback address, else None."""
    try:
        parts = urlsplit(url.strip())
        host = parts.hostname or ""
        if parts.scheme != "http" or parts.path not in ("", "/") or parts.query or parts.username:
            return None
        if host != "localhost" and not ipaddress.ip_address(host).is_loopback:
            return None
    except ValueError:
        return None
    return f"http://{parts.netloc}"


def token_hash(token):
    return hashlib.sha256(token.encode()).hexdigest()


def _cast(settings, ip):
    """The registered Cast display at `ip`, or None."""
    return next((c for c in settings.get("casts", []) if isinstance(c, dict) and ip and c.get("ip") == ip), None)


def identify(settings, ip, key):
    """Which screen is asking, as (identity, kind, name), or None if it can't be told apart.

    A registered Cast display sending its display key is "cast:<ip>"; any other
    screen sending a well-formed key of its own is that key's hash. Names come
    from what Hub knows, never from the screen, so a screen can't call itself
    "Lake Office display".
    """
    if not isinstance(key, str):
        return None
    cast = _cast(settings, ip)
    if cast and screen_key.valid(ip, key):
        return f"cast:{ip}", "cast", str(cast.get("name") or "") or f"Cast display at {ip}"
    if SCREEN_TOKEN.fullmatch(key):
        return token_hash(key), "screen", f"Screen at {ip}"
    return None


def may_answer(settings, ip, key=None, paired=None):
    """Whether the device at `ip`, sending screen key `key`, may answer a Claude question.

    This Mac, or a screen the owner paired. A paired Cast display must still be
    registered and send its display key, so removing it takes answering away.
    """
    if ip in LOOPBACK:
        return True
    who = identify(settings, ip, key)
    return bool(who) and who[0] in (paired or {})


def screen_entry(q):
    """The part of a helper question a screen needs, or None if it is malformed."""
    if not isinstance(q, dict) or q.get("kind") not in KINDS or not isinstance(q.get("id"), str):
        return None
    a2ui = q.get("a2ui")
    if not isinstance(a2ui, list) or not a2ui:
        return None
    return {
        "id": q["id"],
        "kind": q["kind"],
        "project": str(q.get("project") or ""),
        "summary": str(q.get("summary") or ""),
        "expires_at": str(q.get("expires_at") or ""),
        "a2ui": a2ui,
    }


class ClaudeQuestions(Plugin):
    id = "claude_questions"
    name = "claude_questions.name"
    icon = "bot"
    description = "claude_questions.description"
    category = "agents"
    interval = 2
    # Off until the owner turns it on: it talks to the Remote helper and can
    # approve Claude Code's tool calls.
    opt_in = True
    settings = [
        field("chime", "claude_questions.chime", kind="select", default=DEFAULT_CHIME, quick=True,
              choices=[["none", "claude_questions.no_chime"], *[[n, f"core.sound_{n}"] for n in SOUNDS]],
              help="claude_questions.chime_help"),
        field("chime_repeat", "claude_questions.chime_repeat", kind="select", default="0",
              choices=[["0", "claude_questions.repeat_never"], ["15", "claude_questions.repeat_15"],
                       ["30", "claude_questions.repeat_30"], ["60", "claude_questions.repeat_60"]],
              help="claude_questions.chime_repeat_help"),
        field("announce_on", "claude_questions.announce_on", default="",
              help="claude_questions.announce_on_help"),
        field("announce_text", "claude_questions.announce_text", default="",
              help="claude_questions.announce_text_help"),
        field("helper_url", "claude_questions.helper_url", default=DEFAULT_HELPER,
              help="claude_questions.helper_url_help"),
    ]
    widgets = [
        dict(type="claude_questions.card", may=[], label="claude_questions.widget", icon="bot", w=8, h=6,
             fields=[]),
    ]

    async def start(self):
        self.reason = None
        self.speaker_problem = None
        self._seen = set()
        self._announcing = None
        self.pairing = {}   # request id -> a screen waiting for the owner
        self.decided = {}   # identity -> ("allow" | "deny", when)
        stored = await self.storage.get("paired", {})
        self.paired = stored if isinstance(stored, dict) else {}

    async def stop(self):
        if self._announcing and not self._announcing.done():
            self._announcing.cancel()

    def status(self):
        return self.error or self.reason or self.speaker_problem

    @property
    def always(self):
        # DashHub polls only while a screen is open. An announcement is for when
        # nobody is looking, so with a display named, keep asking the helper.
        return bool(str(self.config.get("announce_on") or "").strip())

    def _helper(self):
        url = loopback_url(self.config.get("helper_url") or DEFAULT_HELPER)
        if url is None:
            raise RuntimeError(self.t("claude_questions.helper_must_be_loopback"))
        return url

    def _token_files(self):
        named = os.environ.get("VITRUVIAN_HUB_REMOTE_TOKEN_FILE")
        if named:
            return [pathlib.Path(named).expanduser()]
        return [pathlib.Path(self.host.data).parent.parent / ATRIUM_TOKEN, pathlib.Path(HOME_TOKEN).expanduser()]

    def _token(self):
        for path in self._token_files():
            try:
                token = path.read_text().strip()
            except OSError:
                continue
            if token:
                return token
        return None

    async def poll(self):
        token = self._token()
        if not token:
            self.reason = self.t("claude_questions.not_paired")
            return {"available": False, "pending": []}
        url = self._helper() + "/v1/claude/questions"
        async with self.http.get(url, headers={"Authorization": f"Bearer {token}"}, timeout=TIMEOUT) as r:
            if r.status in (401, 403):
                self.reason = self.t("claude_questions.token_refused")
                return {"available": False, "pending": []}
            if r.status == 404:
                self.reason = self.t("claude_questions.helper_too_old")
                return {"available": False, "pending": []}
            r.raise_for_status()
            body = await r.json()
        self.reason = None if body.get("enabled") else self.t("claude_questions.hook_off")
        pending = [e for e in map(screen_entry, body.get("pending") or []) if e]
        self._announce_new(pending)
        await self._check_pairing(token)
        return {"available": True, "enabled": bool(body.get("enabled")), "pending": pending, **self._sound()}

    def _sound(self):
        """The chime settings a screen plays with, kept to known values."""
        chime = self.config.get("chime") or DEFAULT_CHIME
        repeat = str(self.config.get("chime_repeat") or "0")
        return {"chime": chime if chime in SOUNDS else "none", "chime_repeat": int(repeat) if repeat in REPEATS else 0}

    def _speaker_tool(self):
        named = os.environ.get("VITRUVIAN_HUB_SPEAKER_TOOL")
        tool = pathlib.Path(named).expanduser() if named else pathlib.Path(self.host.data).parents[2] / SPEAKER_TOOL
        return tool if os.access(tool, os.X_OK) else None

    def _announce_new(self, pending):
        """Ask Vitruvian Speaker to announce once when new questions arrive.

        One announcement per poll that finds new ones, however many, and none
        while the last is still being spoken. Off until the owner names a display.
        """
        ids = {q["id"] for q in pending}
        new = ids - self._seen
        self._seen = ids
        target = str(self.config.get("announce_on") or "").strip()
        if not target:
            self.speaker_problem = None
            return
        if not new or (self._announcing and not self._announcing.done()):
            return
        text = str(self.config.get("announce_text") or "").strip() or self.t("claude_questions.announce_default")
        self._announcing = asyncio.create_task(self._announce(target, text))

    async def _announce(self, target, text):
        tool = self._speaker_tool()
        if tool is None:
            self.speaker_problem = self.t("claude_questions.speaker_missing")
            return
        # --home-only: that one Google display, by Assistant broadcast, whatever
        # Speaker's own outputs are set to. Quiet hours and snooze still apply.
        # "--" so a message starting with "-" is never read as a flag.
        proc = await asyncio.create_subprocess_exec(
            str(tool), "--broadcast-cli", "--home-only", "-t", target, "--", text,
            stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.DEVNULL, stderr=asyncio.subprocess.PIPE)
        try:
            _, err = await asyncio.wait_for(proc.communicate(), SPEAKER_TIMEOUT)
        except asyncio.TimeoutError:
            proc.kill()
            await proc.wait()
            self.speaker_problem = self.t("claude_questions.speaker_failed", reason="timed out")
            return
        if proc.returncode == 0:
            self.speaker_problem = None
        else:
            reason = (err or b"").decode(errors="replace").strip().splitlines()
            self.speaker_problem = self.t("claude_questions.speaker_failed",
                                          reason=(reason[-1] if reason else f"exit {proc.returncode}")[:200])

    def redact(self, key, value):
        # A view-only screen learns how many questions wait, not what they say.
        if key == self.id and isinstance(value, dict):
            return {"available": value.get("available", False), "count": len(value.get("pending") or []),
                    "pending": [], "chime": "none", "chime_repeat": 0}
        return value

    def routes(self):
        return [("POST", "answer", self.answer), ("POST", "busy", self.busy),
                ("GET", "pair", self.pair_status), ("POST", "pair", self.pair_request),
                ("GET", "screens", self.screens), ("POST", "screens_answer", self.screens_answer),
                ("POST", "screens_forget", self.screens_forget)]

    # -- Pairing ------------------------------------------------------------

    def _who(self, req):
        return identify(req.app["settings"], req.remote, req.headers.get(screen_key.HEADER))

    def _waiting(self, identity):
        return next((p for p in self.pairing.values() if p["identity"] == identity), None)

    def _status_for(self, identity):
        self._expire_pairing()
        out = {"paired": identity in self.paired, "pending": None, "denied": False}
        if out["paired"]:
            return out
        p = self._waiting(identity)
        if p:
            out["pending"] = {"code": p["code"], "expires_at": _iso(p["expires"])}
        decided = self.decided.get(identity)
        out["denied"] = bool(decided and decided[0] == "deny" and time.time() - decided[1] < DECIDED_KEEP)
        return out

    async def pair_status(self, req):
        """A screen asks whether it is paired, or waiting with a code."""
        if req.remote in LOOPBACK:
            return web.json_response({"paired": True, "pending": None, "denied": False})
        who = self._who(req)
        if not who:
            return web.json_response({"paired": False, "pending": None, "denied": False, "can_pair": False})
        return web.json_response(self._status_for(who[0]))

    async def pair_request(self, req):
        """A screen asks to be paired: it gets a code to show, and the owner is asked."""
        if req.remote in LOOPBACK:
            return web.json_response({"paired": True, "pending": None, "denied": False})
        who = self._who(req)
        if not who:
            return web.json_response({"error": self.t("claude_questions.pair_no_key")}, status=400)
        identity, kind, name = who
        if identity in self.paired or self._waiting(identity):
            return web.json_response(self._status_for(identity))
        self._expire_pairing()
        if len(self.pairing) >= PAIR_MAX:
            return web.json_response({"error": self.t("claude_questions.pair_busy")}, status=429)
        code = f"{secrets.randbelow(10 ** 6):06d}"
        pid = secrets.token_hex(6)
        self.pairing[pid] = {"id": pid, "identity": identity, "kind": kind, "screen": name, "ip": req.remote,
                             "code": code, "expires": time.time() + PAIR_TTL, "helper_id": None}
        self.decided.pop(identity, None)
        self.pairing[pid]["helper_id"] = await self._ask_phone(name, code)
        return web.json_response(self._status_for(identity))

    async def _ask_phone(self, screen, code):
        """Puts the request on the phone through the helper; its id, or None (no helper, or one older than v1.20)."""
        token = self._token()
        if not token:
            return None
        try:
            async with self.http.post(self._helper() + "/v1/hub/pair", json={"screen": screen, "code": code},
                                      headers={"Authorization": f"Bearer {token}"}, timeout=TIMEOUT) as r:
                if r.status != 200:
                    return None
                body = await r.json()
        except Exception:
            return None
        return body.get("id") if isinstance(body, dict) and isinstance(body.get("id"), str) else None

    async def _withdraw(self, helper_id):
        token = self._token()
        if not helper_id or not token:
            return
        try:
            async with self.http.post(self._helper() + "/v1/hub/pair/cancel", json={"id": helper_id},
                                      headers={"Authorization": f"Bearer {token}"}, timeout=TIMEOUT) as r:
                await r.text()
        except Exception:
            pass

    def _expire_pairing(self):
        now = time.time()
        for pid in [k for k, p in self.pairing.items() if p["expires"] <= now]:
            del self.pairing[pid]
        for identity in [k for k, (_, at) in self.decided.items() if now - at > DECIDED_KEEP]:
            del self.decided[identity]

    async def _decide(self, pid, allow, withdraw):
        p = self.pairing.pop(pid, None)
        if not p:
            return False
        if allow:
            self.paired[p["identity"]] = {"screen": p["screen"], "kind": p["kind"], "paired_at": _iso(time.time())}
            await self.storage.set("paired", self.paired)
        self.decided[p["identity"]] = ("allow" if allow else "deny", time.time())
        if withdraw:
            await self._withdraw(p["helper_id"])
        return True

    async def _check_pairing(self, token):
        """Picks up answers given on the phone (each poll, while a screen waits)."""
        self._expire_pairing()
        for pid, p in list(self.pairing.items()):
            if not p["helper_id"]:
                continue
            try:
                async with self.http.get(self._helper() + "/v1/hub/pair", params={"id": p["helper_id"]},
                                         headers={"Authorization": f"Bearer {token}"}, timeout=TIMEOUT) as r:
                    body = await r.json() if r.status == 200 else {}
            except Exception:
                continue
            decision = body.get("decision") if isinstance(body, dict) else None
            if decision in ("allow", "deny"):
                await self._decide(pid, decision == "allow", withdraw=False)
            elif decision == "expired":
                p["helper_id"] = None  # the Mac can still answer until the code runs out

    def _owner(self, req):
        """Only Atrium on this Mac, which holds the Hub's admin token, decides who pairs."""
        secret = os.environ.get("VITRUVIAN_HUB_ADMIN_TOKEN", "")
        auth = req.headers.get("Authorization", "")
        given = auth[7:] if auth.startswith("Bearer ") else ""
        if req.remote not in LOOPBACK or not secret or not hmac.compare_digest(given.encode(), secret.encode()):
            raise web.HTTPForbidden()

    def _prune(self, settings):
        """Forgets Cast displays that are no longer registered."""
        gone = [k for k in self.paired if k.startswith("cast:") and not _cast(settings, k[5:])]
        for k in gone:
            del self.paired[k]
        return bool(gone)

    async def screens(self, req):
        """For Atrium's panel: screens waiting with a code, and screens already paired."""
        self._owner(req)
        self._expire_pairing()
        if self._prune(req.app["settings"]):
            await self.storage.set("paired", self.paired)
        return web.json_response({
            "pending": [{"id": p["id"], "screen": p["screen"], "code": p["code"], "expires_at": _iso(p["expires"])}
                        for p in self.pairing.values()],
            "paired": [{"id": k, "screen": v.get("screen", ""), "kind": v.get("kind", ""),
                        "paired_at": v.get("paired_at", "")} for k, v in self.paired.items()],
        })

    async def screens_answer(self, req):
        self._owner(req)
        body = await req.json()
        if not isinstance(body, dict) or not isinstance(body.get("id"), str) or not isinstance(body.get("allow"), bool):
            raise web.HTTPBadRequest()
        if not await self._decide(body["id"], body["allow"], withdraw=True):
            return web.json_response({"error": self.t("claude_questions.pair_gone")}, status=404)
        return web.json_response({})

    async def screens_forget(self, req):
        self._owner(req)
        body = await req.json()
        if not isinstance(body, dict) or not isinstance(body.get("id"), str):
            raise web.HTTPBadRequest()
        if self.paired.pop(body["id"], None) is None:
            return web.json_response({"error": self.t("claude_questions.pair_gone")}, status=404)
        await self.storage.set("paired", self.paired)
        return web.json_response({})

    def _kind(self, question_id):
        """The kind of a question from the last poll, or None if it is not listed."""
        for q in (self.host.state.get(self.id) or {}).get("pending") or []:
            if q.get("id") == question_id:
                return q.get("kind")
        return None

    async def _body(self, req):
        """The JSON object a screen sent, after the access and size checks."""
        if not may_answer(req.app["settings"], req.remote, req.headers.get(screen_key.HEADER), self.paired):
            raise web.HTTPForbidden(text=json.dumps({"error": self.t("claude_questions.not_allowed")}),
                                    content_type="application/json")
        if req.content_length is not None and req.content_length > MAX_BODY:
            raise web.HTTPRequestEntityTooLarge(max_size=MAX_BODY, actual_size=req.content_length)
        try:
            body = await req.json()
        except ValueError:
            raise web.HTTPBadRequest()
        if not isinstance(body, dict):
            raise web.HTTPBadRequest()
        return body

    async def busy(self, req):
        """Someone is answering a form or link on this screen: ask the helper to
        hold it off the Mac (helper API v1.19). An older helper answers 404,
        which the screen treats as no extension."""
        body = await self._body(req)
        if not isinstance(body.get("id"), str) or not body["id"]:
            raise web.HTTPBadRequest()
        token = self._token()
        if not token:
            raise web.HTTPServiceUnavailable(text=self.t("claude_questions.not_paired"))
        async with self.http.post(self._helper() + "/v1/claude/questions/busy", json={"id": body["id"]},
                                  headers={"Authorization": f"Bearer {token}"}, timeout=TIMEOUT) as r:
            text = await r.text()
            status = r.status
        if status == 200:
            self.refresh()  # the list carries the new deadline
        if status in (200, 400, 404):
            return web.Response(status=status, text=text, content_type="application/json")
        raise web.HTTPBadGateway()

    async def answer(self, req):
        body = await self._body(req)
        action = body.get("action")
        if (not isinstance(body.get("id"), str) or not isinstance(action, dict)
                or not isinstance(action.get("name"), str) or not isinstance(action.get("context", {}), dict)):
            raise web.HTTPBadRequest()
        # A display has no browser to open an MCP server's page in, so "Open link"
        # would accept the request while nobody ever signs in. Decline and "Show it
        # on the Mac" still work; the phone opens links itself.
        if action["name"] == "open" and self._kind(body["id"]) == "link":
            return web.json_response({"error": self.t("claude_questions.open_elsewhere")}, status=400)
        token = self._token()
        if not token:
            raise web.HTTPServiceUnavailable(text=self.t("claude_questions.not_paired"))
        payload = {"id": body["id"], "action": {"name": action["name"], "context": action.get("context", {})}}
        async with self.http.post(self._helper() + "/v1/claude/questions/answer", json=payload,
                                  headers={"Authorization": f"Bearer {token}"}, timeout=TIMEOUT) as r:
            text = await r.text()
            status = r.status
        self.refresh()
        # The helper's own verdict: 200 answered, 400 a reason to show, 404 gone.
        if status in (200, 400, 404):
            return web.Response(status=status, text=text, content_type="application/json")
        raise web.HTTPBadGateway()


def _iso(epoch):
    return datetime.fromtimestamp(epoch, timezone.utc).isoformat().replace("+00:00", "Z")
