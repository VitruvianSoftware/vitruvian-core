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

"""Vitruvian PagerDuty widget: open incidents, who is on call, one-tap Acknowledge.

Everything goes through `pdctl`, the PagerDuty command line the Vitruvian
PagerDuty extension and MCP server share (see
apps/mcp/vitruvian-pagerduty-mcp/atrium-extension/src/pd_bridge.rs). It runs
with an argv list, never a shell, so nothing an incident says (a title, a
service name) can become a command, and an incident id is checked before it is
passed, so it can never look like a flag. A missing `pdctl`, PagerDuty not set
up, a timeout or unreadable output become a state the widget explains; none of
them reaches the Hub server as an exception.
"""

import asyncio
import json
import os
from pathlib import Path
import re
import shutil
import time

from aiohttp import web

from dashhub.api import Plugin, field

# How long a read (`snapshot`) and a write (`action`) may take, as pd_bridge.rs.
READ_TIMEOUT = 20
ACTION_TIMEOUT = 40
# The most output kept from one run, and the most characters of a failure's words.
OUTPUT_LIMIT = 2 * 1024 * 1024
MESSAGE_LIMIT = 240
# The most incidents and on-call rows kept in state.
MAX_INCIDENTS = 50
MAX_ONCALL = 20

_ID = re.compile(r"[A-Za-z0-9_-]{1,64}")
ACTIVE = ("triggered", "acknowledged")


def pdctl_binary(home=None):
    """Where `pdctl` is, in pd_bridge.rs's order: PDCTL_BIN, ~/.local/bin,
    /opt/homebrew/bin, /usr/local/bin, then PATH. None when it is nowhere."""
    candidates = []
    env_bin = os.environ.get("PDCTL_BIN", "").strip()
    if env_bin:
        candidates.append(Path(env_bin).expanduser())
    base = Path(home) if home is not None else Path.home()
    candidates += [
        base / ".local" / "bin" / "pdctl",
        Path("/opt/homebrew/bin/pdctl"),
        Path("/usr/local/bin/pdctl"),
    ]
    for path in candidates:
        if path.is_file() and os.access(path, os.X_OK):
            return str(path)
    return shutil.which("pdctl")


def valid_incident_id(value):
    """An id PagerDuty could have made: letters, digits, `_` and `-`, not
    starting with `-`, at most 64 long. Anything else is never passed on."""
    return isinstance(value, str) and not value.startswith("-") and bool(_ID.fullmatch(value))


def tidy(words):
    """A failure's words: the first non-empty line, no control characters, short."""
    line = next((ln.strip() for ln in str(words or "").splitlines() if ln.strip()), "")
    line = "".join(c for c in line if c.isprintable())
    return line[:MESSAGE_LIMIT] + "..." if len(line) > MESSAGE_LIMIT else line


def words_of(stdout):
    """The words in a JSON error answer (`error`, `message`), if any."""
    try:
        value = json.loads(stdout.strip())
    except (ValueError, AttributeError):
        return None
    if not isinstance(value, dict):
        return None
    for key in ("error", "message"):
        got = value.get(key)
        if isinstance(got, str) and got:
            return got
        if isinstance(got, dict) and isinstance(got.get("message"), str):
            return got["message"]
    return None


def _text(value, *keys):
    """The first usable text among `keys`: a string, a number, or an object's name/summary."""
    if not isinstance(value, dict):
        return None
    for key in keys:
        got = value.get(key)
        if isinstance(got, bool):
            continue
        if isinstance(got, str) and got.strip():
            return got.strip()
        if isinstance(got, (int, float)):
            return str(got)
        if isinstance(got, dict):
            name = got.get("name") or got.get("summary")
            if isinstance(name, str) and name.strip():
                return name.strip()
    return None


def _bool(value, *keys):
    for key in keys:
        got = value.get(key) if isinstance(value, dict) else None
        if isinstance(got, bool):
            return got
    return None


def _int(value, *keys):
    for key in keys:
        got = value.get(key) if isinstance(value, dict) else None
        if isinstance(got, int) and not isinstance(got, bool) and got >= 0:
            return got
    return None


def _incident(row):
    iid = _text(row, "id")
    if not iid or not valid_incident_id(iid):
        return None
    status = (_text(row, "status") or "").lower()
    if status in ("acked", "ack"):
        status = "acknowledged"
    if status not in ACTIVE:
        return None
    url = _text(row, "html_url")
    return {
        "id": iid,
        "number": _text(row, "incident_number", "number"),
        "title": _text(row, "title", "summary") or "",
        "status": status,
        "urgency": (_text(row, "urgency") or "").lower() or None,
        "priority": _text(row, "priority"),
        "service": _text(row, "service"),
        "created_at": _text(row, "created_at"),
        "html_url": url if url and url.startswith("https://") else None,
        "assigned_to_me": _bool(row, "assigned_to_me") or False,
    }


def _oncall(row):
    user = _text(row, "user_name", "user")
    if not user:
        return None
    return {
        "user": user,
        "schedule": _text(row, "schedule_name", "schedule"),
        "policy": _text(row, "escalation_policy", "policy"),
        "level": _int(row, "level", "escalation_level"),
        "until": _text(row, "end", "until"),
        "is_me": _bool(row, "is_me", "me", "mine") or False,
    }


def normalize_snapshot(raw, now=None):
    """`pdctl snapshot --json`, read leniently (a missing key is None, an
    unknown one is ignored), as the widget's state."""
    if not isinstance(raw, dict):
        return failure_state("failed", "pdctl gave an answer this widget does not read")
    incidents = [i for i in (_incident(r) for r in raw.get("incidents") or []) if i]
    # Triggered first, then high urgency, keeping pdctl's newest-first order inside each.
    incidents.sort(key=lambda i: (i["status"] != "triggered", i["urgency"] != "high"))
    rows = raw.get("oncalls") if isinstance(raw.get("oncalls"), list) else raw.get("oncall")
    oncall = [o for o in (_oncall(r) for r in rows or []) if o]
    oncall.sort(key=lambda o: (not o["is_me"], o["level"] if o["level"] is not None else 99))
    configured = _bool(raw, "configured")
    configured = True if configured is None else configured
    errors = [tidy(e) for e in raw.get("errors") or [] if isinstance(e, str) and e.strip()]
    state = {
        "available": True,
        "configured": configured,
        "error": None if configured else "unconfigured",
        "message": None,
        "setup_command": _text(raw, "setup_command") if not configured else None,
        "stale": bool(raw.get("stale")),
        "fetched_at": int(time.time() if now is None else now),
        "counts": {
            "triggered": sum(1 for i in incidents if i["status"] == "triggered"),
            "acknowledged": sum(1 for i in incidents if i["status"] == "acknowledged"),
        },
        "me_on_call": any(o["is_me"] for o in oncall),
        "incidents": incidents[:MAX_INCIDENTS],
        "oncall": oncall[:MAX_ONCALL],
        "warnings": errors[:5] if configured else [],
    }
    return state


def failure_state(code, message=None, now=None):
    """What the widget shows when there is no snapshot: `missing` (no pdctl),
    `unconfigured` (PagerDuty not set up) or `failed` (it ran and failed)."""
    return {
        "available": code != "missing",
        "configured": code not in ("missing", "unconfigured"),
        "error": code,
        "message": tidy(message) if message else None,
        "setup_command": None,
        "stale": False,
        "fetched_at": int(time.time() if now is None else now),
        "counts": {"triggered": 0, "acknowledged": 0},
        "me_on_call": False,
        "incidents": [],
        "oncall": [],
        "warnings": [],
    }


class PdctlError(Exception):
    """`pdctl` is missing, failed, timed out, or answered with unreadable JSON."""

    def __init__(self, code, message=""):
        super().__init__(message or code)
        self.code = code
        self.message = message


async def run_pdctl(args, timeout, binary=None):
    """Runs `pdctl <args>` (argv, no shell) and returns (exit code, stdout, stderr)."""
    exe = binary or pdctl_binary()
    if not exe:
        raise PdctlError("missing", "pdctl was not found")
    try:
        proc = await asyncio.create_subprocess_exec(
            exe,
            *args,
            stdin=asyncio.subprocess.DEVNULL,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
        )
    except FileNotFoundError:
        raise PdctlError("missing", "pdctl was not found") from None
    except OSError as e:
        raise PdctlError("failed", f"pdctl could not run: {e.strerror or e}") from None
    try:
        stdout, stderr = await asyncio.wait_for(proc.communicate(), timeout=timeout)
    except asyncio.TimeoutError:
        try:
            proc.kill()
        except ProcessLookupError:
            pass
        await proc.wait()
        raise PdctlError("failed", "pdctl took too long") from None
    out = (stdout or b"")[:OUTPUT_LIMIT].decode("utf-8", "replace")
    err = (stderr or b"")[:OUTPUT_LIMIT].decode("utf-8", "replace")
    return proc.returncode, out, err


def _failure_words(code, out, err):
    words = tidy(words_of(out) or "") or tidy(err)
    return words or f"pdctl failed (exit {code})"


class VitruvianPagerDuty(Plugin):
    id = "vitruvian_pagerduty"
    name = "vitruvian_pagerduty.name"
    icon = "siren"
    description = "vitruvian_pagerduty.description"
    category = "agents"
    interval = 30
    opt_in = True
    widgets = [
        dict(
            type="vitruvian_pagerduty.incidents",
            may=[],
            label="vitruvian_pagerduty.widget",
            icon="siren",
            w=4,
            h=4,
            fields=[
                field("oncall", "vitruvian_pagerduty.show_oncall", kind="bool", default=True),
                field("mine", "vitruvian_pagerduty.only_mine", kind="bool", default=False),
            ],
        ),
    ]

    async def start(self):
        self._last = None
        self._lock = asyncio.Lock()

    def routes(self):
        return [("POST", "refresh", self.refresh_route), ("POST", "ack", self.ack_route)]

    def redact(self, key, value):
        """A view-only screen learns how many incidents are open, how urgent,
        and whether this person is on call: never titles, services, links,
        who is on call or any error text (which can carry an email)."""
        if key != self.id or not isinstance(value, dict):
            return value
        incidents = [
            {
                "id": "",
                "number": None,
                "title": "",
                "status": i.get("status"),
                "urgency": i.get("urgency"),
                "priority": i.get("priority"),
                "service": None,
                "created_at": i.get("created_at"),
                "html_url": None,
                "assigned_to_me": False,
            }
            for i in value.get("incidents") or []
            if isinstance(i, dict)
        ]
        return {
            **value,
            "incidents": incidents,
            "oncall": [],
            "message": None,
            "setup_command": None,
            "warnings": [],
            "redacted": True,
        }

    async def _snapshot(self, refresh=False):
        args = ["snapshot", "--json"] + (["--refresh"] if refresh else [])
        try:
            code, out, err = await run_pdctl(args, READ_TIMEOUT)
        except PdctlError as e:
            return failure_state(e.code, e.message)
        try:
            raw = json.loads(out.strip()) if out.strip() else None
        except ValueError:
            raw = None
        if code != 0:
            if isinstance(raw, dict) and raw.get("configured") is False:
                return normalize_snapshot(raw)
            return failure_state("failed", _failure_words(code, out, err))
        if raw is None:
            return failure_state("failed", "pdctl gave unreadable JSON")
        return normalize_snapshot(raw)

    def _publish(self, state):
        # fetched_at changes every run: compare without it so a quiet board does not re-send.
        same = self._last is not None and {**self._last, "fetched_at": 0} == {**state, "fetched_at": 0}
        self._last = state
        if not same:
            self.publish(state)

    async def poll(self):
        async with self._lock:
            state = await self._snapshot()
        self._publish(state)

    def _guard(self, req):
        origin = req.headers.get("Origin")
        if origin and origin != f"http://{req.host}":
            raise web.HTTPForbidden()
        if req.get("role") not in ("admin", "control"):
            raise web.HTTPForbidden()

    async def refresh_route(self, req):
        self._guard(req)
        async with self._lock:
            state = await self._snapshot(refresh=True)
        self._publish(state)
        return web.json_response({"ok": state.get("error") is None})

    async def ack_route(self, req):
        self._guard(req)
        try:
            body = await req.json()
        except Exception:
            body = None
        iid = body.get("id") if isinstance(body, dict) else None
        if not valid_incident_id(iid):
            return web.json_response({"ok": False, "error": "bad_id"}, status=400)
        async with self._lock:
            try:
                code, out, err = await run_pdctl(["action", "ack", iid, "--json"], ACTION_TIMEOUT)
            except PdctlError as e:
                return web.json_response({"ok": False, "error": e.code, "message": tidy(e.message)}, status=502)
            ok = code == 0
            if ok:
                # Success is the exit status; an answer that says `ok: false` anyway is believed.
                try:
                    answer = json.loads(out.strip())
                except ValueError:
                    answer = None
                if isinstance(answer, dict) and answer.get("ok") is False:
                    ok = False
            if not ok:
                return web.json_response(
                    {"ok": False, "error": "failed", "message": _failure_words(code, out, err)}, status=502
                )
            state = await self._snapshot(refresh=True)
        self._publish(state)
        return web.json_response({"ok": True, "id": iid})
