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

"""Dev Focus: one widget for the things that interrupt a developer at the desk.

Vitruvian Hub only: not part of upstream DashHub (see local-changes.tsv).

It reads three Vitruvian tools on this Mac and offers a few switches:

* Vitruvian Courier: unread chats and the newest few previews, over Courier's
  loopback API (POST /v0/mcp, tool search_chats) with Courier's API token.
* Vitruvian Remote: the paired phone's battery, charging and call state, and
  whether Keep Mac Awake is on, from the Remote helper's loopback API
  (/v1/phone, /v1/inhibit, /v1/alerts/battery, /v1/host) with its pairing token.
* Vitruvian Speaker: whether announcements are on (the "enabled" key of its
  settings.json).

Switches: Keep Mac Awake (POST /v1/inhibit), Speaker on/off (an atomic rewrite
of settings.json that changes only "enabled"), Silence an incoming call (POST
/v1/phone/call-action, mute_ringer), and two presets, Deep Focus and Desk Ready.

Boundaries:

* Hub -> tools: loopback URLs only. Tokens are read from ToolData on this Mac
  and stay in this process; no screen sees them.
* Screen -> Hub: every POST route here checks the screen's role (admin or
  control) and, when the browser sent one, that Origin is this Hub. The
  @action entry points take no request; DashHub reaches them only through its
  own POST routes, where routes/base.py already refuses view-only screens and
  cross-site requests before any action runs.
* View-only screens get redact()ed state: no chat titles or previews, no caller
  name or number, no phone or Mac names.
"""

import asyncio
import fcntl
import ipaddress
import json
import os
import pathlib
import tempfile
import time
from urllib.parse import urlsplit

from aiohttp import ClientTimeout, web

from dashhub.api import Plugin, action, field

DEFAULT_COURIER = "http://127.0.0.1:23390"
DEFAULT_REMOTE = "http://127.0.0.1:7411"
# Under Atrium every tool keeps its data in ToolData/<tool id>; Hub's DashHub
# data is ToolData/dev.vitruvian.hub/dashhub, so ToolData is two levels up.
COURIER_DIR = pathlib.Path("dev.vitruvian.courier")
REMOTE_TOKEN = pathlib.Path("dev.vitruvian.remote") / "config" / "token"
HOME_REMOTE_TOKEN = "~/.config/vitruvian-remote-agent/token"
SPEAKER_SETTINGS = pathlib.Path("dev.vitruvian.speaker") / "settings.json"
TIMEOUT = ClientTimeout(total=4)
PREVIEWS = 3
PREVIEW_CHARS = 140
MAX_SETTINGS_BYTES = 1 << 20
PRESETS = {
    # Deep Focus: nothing speaks, the phone stays quiet, the Mac stays awake.
    "deep_focus": {"keep_awake": True, "speaker": False, "silence_call": True},
    # Desk Ready: back to normal, announcements on, the Mac may sleep again.
    "desk_ready": {"keep_awake": False, "speaker": True, "silence_call": False},
}
ACTIVE_CALL = {"ringing", "offhook", "active", "incoming"}


def loopback_url(url):
    """`url` as http://host:port when it is plain http on a loopback address, else None."""
    try:
        parts = urlsplit(str(url or "").strip())
        host = parts.hostname or ""
        if parts.scheme != "http" or parts.path not in ("", "/") or parts.query or parts.username:
            return None
        if host != "localhost" and not ipaddress.ip_address(host).is_loopback:
            return None
    except ValueError:
        return None
    return f"http://{parts.netloc}"


def guard(req):
    """Refuse a request from another site, or from a screen that may only look."""
    origin = req.headers.get("Origin")
    if origin and origin != f"http://{req.host}":
        raise web.HTTPForbidden()
    if req.get("role") not in ("admin", "control"):
        raise web.HTTPForbidden()


def _read_text(path):
    try:
        return pathlib.Path(path).expanduser().read_text("utf-8").strip()
    except (OSError, UnicodeDecodeError):
        return ""


def _int(value):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return None
    return int(value)


def read_speaker_enabled(path):
    """Speaker's "enabled" flag, or None when Speaker is not installed or its file is unreadable."""
    try:
        raw = json.loads(pathlib.Path(path).read_text("utf-8"))
    except (OSError, ValueError):
        return None
    if not isinstance(raw, dict):
        return None
    value = raw.get("enabled", True)
    return value if isinstance(value, bool) else None


def write_speaker_enabled(path, enabled):
    """Set "enabled" in Speaker's settings.json and keep every other key.

    Holds Speaker's own lock (an exclusive flock on settings.json.lock, as its
    FileLock does), writes a temporary file beside it and renames it over the
    original, so a reader never sees half a file. Refuses to create the file:
    a missing file means Speaker is not installed.
    """
    if not isinstance(enabled, bool):
        raise ValueError("enabled must be a boolean")
    path = pathlib.Path(path)
    if not path.is_file():
        raise FileNotFoundError(str(path))
    lock_path = path.with_name(path.name + ".lock")
    with open(lock_path, "a") as lock:
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
        try:
            text = path.read_text("utf-8")
            if len(text.encode("utf-8")) > MAX_SETTINGS_BYTES:
                raise ValueError("settings.json is too large")
            data = json.loads(text)
            if not isinstance(data, dict):
                raise ValueError("settings.json is not a JSON object")
            data["enabled"] = enabled
            mode = path.stat().st_mode & 0o777
            fd, tmp = tempfile.mkstemp(prefix=".settings.", suffix=".tmp", dir=str(path.parent))
            try:
                with os.fdopen(fd, "w", encoding="utf-8") as out:
                    json.dump(data, out, indent=2, sort_keys=True)
                    out.write("\n")
                    out.flush()
                    os.fsync(out.fileno())
                os.chmod(tmp, mode or 0o600)
                os.replace(tmp, path)
            except BaseException:
                try:
                    os.unlink(tmp)
                except OSError:
                    pass
                raise
        finally:
            fcntl.flock(lock.fileno(), fcntl.LOCK_UN)
    return data


def courier_summary(result):
    """Unread count and the newest few unread previews from Courier's search_chats result."""
    chats = result.get("chats") if isinstance(result, dict) else None
    unread_chats = []
    total = 0
    for c in chats or []:
        if not isinstance(c, dict) or c.get("isArchived") or c.get("isMuted"):
            continue
        n = _int(c.get("unreadCount")) or 0
        if n <= 0:
            continue
        total += n
        unread_chats.append(c)
    unread_chats.sort(key=lambda c: str(c.get("lastActivity") or ""), reverse=True)
    previews = [{
        "id": str(c.get("id") or ""),
        "title": str(c.get("title") or ""),
        "network": str(c.get("network") or ""),
        "unread": _int(c.get("unreadCount")) or 0,
        "preview": str(c.get("preview") or "")[:PREVIEW_CHARS],
    } for c in unread_chats[:PREVIEWS]]
    return {"available": True, "unread": total, "chats": len(unread_chats), "top": previews}


def remote_summary(phone, inhibit, alerts, host):
    """The paired phone, Keep Mac Awake and the Mac's name from the Remote helper's replies."""
    phone = phone if isinstance(phone, dict) else {}
    battery = phone.get("battery") if isinstance(phone.get("battery"), dict) else {}
    call = phone.get("call_state") if isinstance(phone.get("call_state"), dict) else {}
    device = phone.get("device") if isinstance(phone.get("device"), dict) else {}
    alerts = alerts if isinstance(alerts, dict) else {}
    inhibit = inhibit if isinstance(inhibit, dict) else {}
    call_state = str(call.get("state") or "idle").lower()
    threshold = _int(alerts.get("threshold_percent"))
    percent = _int(battery.get("percent"))
    return {
        "available": True,
        "phone": {
            "connected": bool(phone.get("connected")),
            "name": str(device.get("name") or device.get("model") or ""),
            "battery": percent,
            "charging": bool(battery.get("charging")),
            "low": bool(alerts.get("triggered")) or (
                percent is not None and threshold is not None and bool(alerts.get("enabled")) and percent <= threshold),
            "call": call_state,
            "in_call": call_state in ACTIVE_CALL,
            "caller": str(call.get("name") or ""),
            "number": str(call.get("number") or ""),
        },
        "inhibit": {"active": bool(inhibit.get("active")), "expires_at": inhibit.get("expires_at")},
        "host": str((host or {}).get("hostname") or "") if isinstance(host, dict) else "",
    }


class VitruvianDevFocus(Plugin):
    id = "vitruvian_dev_focus"
    name = "vitruvian_dev_focus.name"
    icon = "target"
    description = "vitruvian_dev_focus.description"
    category = "agents"
    interval = 15
    opt_in = True
    settings = [
        field("courier_url", "vitruvian_dev_focus.courier_url", default=DEFAULT_COURIER,
              help="vitruvian_dev_focus.loopback_only"),
        field("courier_token", "vitruvian_dev_focus.courier_token", kind="secret", default="",
              help="vitruvian_dev_focus.courier_token_help"),
        field("remote_url", "vitruvian_dev_focus.remote_url", default=DEFAULT_REMOTE,
              help="vitruvian_dev_focus.loopback_only"),
    ]
    widgets = [
        dict(
            type="vitruvian_dev_focus.controls",
            label="vitruvian_dev_focus.widget",
            icon="target",
            w=4,
            h=4,
            may=[
                "vitruvian_dev_focus.keep_awake",
                "vitruvian_dev_focus.speaker",
                "vitruvian_dev_focus.silence_call",
                "vitruvian_dev_focus.deep_focus",
                "vitruvian_dev_focus.desk_ready",
            ],
            fields=[
                field("previews", "vitruvian_dev_focus.show_previews", kind="bool", default=True),
            ],
        ),
    ]

    async def start(self):
        self._last = None

    # -- Where things are -----------------------------------------------------

    def _tooldata(self):
        named = os.environ.get("VITRUVIAN_HUB_TOOLDATA", "").strip()
        if named:
            return pathlib.Path(named).expanduser()
        return pathlib.Path(self.host.data).parent.parent

    def _courier_url(self):
        configured = str(self.config.get("courier_url") or "").strip()
        port = _read_text(self._tooldata() / COURIER_DIR / "port")
        if not configured and port.isdigit():
            configured = f"http://127.0.0.1:{int(port)}"
        return loopback_url(configured or DEFAULT_COURIER)

    def _courier_token(self):
        configured = str(self.config.get("courier_token") or "").strip()
        if configured:
            return configured
        named = os.environ.get("VITRUVIAN_HUB_COURIER_TOKEN_FILE", "").strip()
        if named:
            return _read_text(named)
        return _read_text(self._tooldata() / COURIER_DIR / "token")

    def _remote_url(self):
        return loopback_url(self.config.get("remote_url") or DEFAULT_REMOTE)

    def _remote_token(self):
        named = os.environ.get("VITRUVIAN_HUB_REMOTE_TOKEN_FILE", "").strip()
        files = [named] if named else [self._tooldata() / REMOTE_TOKEN, HOME_REMOTE_TOKEN]
        for path in files:
            token = _read_text(path)
            if token:
                return token
        return ""

    def _speaker_settings(self):
        named = os.environ.get("VITRUVIAN_HUB_SPEAKER_SETTINGS", "").strip()
        return pathlib.Path(named).expanduser() if named else self._tooldata() / SPEAKER_SETTINGS

    # -- Reading --------------------------------------------------------------

    async def _get_json(self, url, token):
        headers = {"Authorization": f"Bearer {token}"} if token else {}
        async with self.http.get(url, headers=headers, timeout=TIMEOUT) as r:
            if r.status != 200:
                return None
            return await r.json(content_type=None)

    async def _post_json(self, url, token, body):
        if not token:
            raise RuntimeError(self.t("vitruvian_dev_focus.not_paired"))
        async with self.http.post(url, json=body, headers={"Authorization": f"Bearer {token}"},
                                  timeout=TIMEOUT) as r:
            if r.status in (401, 403):
                raise RuntimeError(self.t("vitruvian_dev_focus.token_refused"))
            if r.status >= 300:
                raise RuntimeError(self.t("vitruvian_dev_focus.request_failed", status=r.status))
            return await r.json(content_type=None)

    async def read_courier(self):
        base = self._courier_url()
        if base is None:
            return {"available": False, "reason": "not_loopback"}
        token = self._courier_token()
        if not token:
            return {"available": False, "reason": "no_token"}
        payload = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": "search_chats", "arguments": {"unreadOnly": True, "limit": 50}}}
        try:
            async with self.http.post(f"{base}/v0/mcp", json=payload, timeout=TIMEOUT, headers={
                    "Authorization": f"Bearer {token}", "Accept": "application/json"}) as r:
                if r.status in (401, 403):
                    return {"available": False, "reason": "token_refused"}
                if r.status != 200:
                    return {"available": False, "reason": "offline"}
                env = await r.json(content_type=None)
        except Exception:
            return {"available": False, "reason": "offline"}
        result = env.get("result") if isinstance(env, dict) else None
        if not isinstance(result, dict) or result.get("isError"):
            return {"available": False, "reason": "offline"}
        text = next((c.get("text") for c in result.get("content") or []
                     if isinstance(c, dict) and c.get("text")), "")
        try:
            return courier_summary(json.loads(text) if text else {})
        except ValueError:
            return {"available": False, "reason": "offline"}

    async def read_remote(self):
        base = self._remote_url()
        if base is None:
            return {"available": False, "reason": "not_loopback"}
        token = self._remote_token()
        try:
            phone = await self._get_json(f"{base}/v1/phone", token)
            inhibit = await self._get_json(f"{base}/v1/inhibit", token)
        except Exception:
            return {"available": False, "reason": "offline"}
        if phone is None and inhibit is None:
            return {"available": False, "reason": "offline"}
        alerts = host = None
        try:
            alerts = await self._get_json(f"{base}/v1/alerts/battery", token)
            host = await self._get_json(f"{base}/v1/host", token)
        except Exception:
            pass
        out = remote_summary(phone, inhibit, alerts, host)
        out["paired"] = bool(token)
        return out

    def read_speaker(self):
        enabled = read_speaker_enabled(self._speaker_settings())
        if enabled is None:
            return {"available": False, "reason": "not_installed"}
        return {"available": True, "enabled": enabled}

    async def snapshot(self):
        courier = await self.read_courier()
        remote = await self.read_remote()
        speaker = self.read_speaker()
        return {
            "courier": courier,
            "remote": remote,
            "speaker": speaker,
            # Flat flags for the actions' `active` paths (state key . field).
            "keep_awake": bool(remote.get("available") and remote["inhibit"]["active"]),
            "speaker_on": bool(speaker.get("available") and speaker["enabled"]),
            "updated_at": int(time.time()),
        }

    async def poll(self):
        state = await self.snapshot()
        changed = {k: v for k, v in state.items() if k != "updated_at"}
        if self._last != changed:
            self._last = changed
            self.publish(state)

    async def _republish(self):
        self._last = None
        await self.poll()

    def redact(self, key, value):
        """A view-only screen sees counts and on/off, never who or what."""
        if key != self.id or not isinstance(value, dict):
            return value
        out = dict(value)
        courier = value.get("courier")
        if isinstance(courier, dict):
            out["courier"] = {**courier, "top": [{"unread": c.get("unread", 0)} for c in courier.get("top") or []
                                                 if isinstance(c, dict)]}
        remote = value.get("remote")
        if isinstance(remote, dict):
            redacted = {**remote, "host": ""}
            if isinstance(remote.get("phone"), dict):
                redacted["phone"] = {**remote["phone"], "name": "", "caller": "", "number": ""}
            out["remote"] = redacted
        return out

    # -- Doing ----------------------------------------------------------------

    async def set_keep_awake(self, enabled):
        base = self._remote_url()
        if base is None:
            raise RuntimeError(self.t("vitruvian_dev_focus.loopback_only"))
        body = {"enabled": bool(enabled)}
        if enabled:
            body["reason"] = "Vitruvian Hub Dev Focus"
        return await self._post_json(f"{base}/v1/inhibit", self._remote_token(), body)

    async def set_speaker(self, enabled):
        path = self._speaker_settings()
        if not path.is_file():
            raise RuntimeError(self.t("vitruvian_dev_focus.speaker_missing"))
        await asyncio.to_thread(write_speaker_enabled, path, bool(enabled))
        return {"enabled": bool(enabled)}

    async def silence_ringer(self):
        base = self._remote_url()
        if base is None:
            raise RuntimeError(self.t("vitruvian_dev_focus.loopback_only"))
        return await self._post_json(f"{base}/v1/phone/call-action", self._remote_token(), {"action": "mute_ringer"})

    async def apply_preset(self, name):
        preset = PRESETS.get(name)
        if preset is None:
            raise ValueError(self.t("vitruvian_dev_focus.unknown_preset"))
        errors = []
        steps = [("keep_awake", lambda: self.set_keep_awake(preset["keep_awake"])),
                 ("speaker", lambda: self.set_speaker(preset["speaker"]))]
        state = self._last or {}
        if preset["silence_call"] and ((state.get("remote") or {}).get("phone") or {}).get("in_call"):
            steps.append(("silence_call", self.silence_ringer))
        for label, step in steps:
            try:
                await step()
            except Exception as e:
                errors.append(f"{label}: {e or type(e).__name__}")
        await self._republish()
        return {"errors": errors}

    @staticmethod
    def _flag(mode, current):
        if mode in ("on", True, "true"):
            return True
        if mode in ("off", False, "false"):
            return False
        return not current

    @action("keep_awake", "vitruvian_dev_focus.keep_awake_action", icon="coffee", icon_on="coffee",
            short="vitruvian_dev_focus.keep_awake", active="vitruvian_dev_focus.keep_awake", fields=[
                field("mode", "vitruvian_dev_focus.mode", kind="select", default="toggle",
                      choices=[["toggle", "vitruvian_dev_focus.toggle"], ["on", "vitruvian_dev_focus.on"],
                               ["off", "vitruvian_dev_focus.off"]])])
    async def keep_awake(self, mode="toggle"):
        await self.set_keep_awake(self._flag(mode, bool((self._last or {}).get("keep_awake"))))
        await self._republish()

    @action("speaker", "vitruvian_dev_focus.speaker_action", icon="volume-2", icon_on="volume-x",
            short="vitruvian_dev_focus.speaker", active="vitruvian_dev_focus.speaker_on", fields=[
                field("mode", "vitruvian_dev_focus.mode", kind="select", default="toggle",
                      choices=[["toggle", "vitruvian_dev_focus.toggle"], ["on", "vitruvian_dev_focus.on"],
                               ["off", "vitruvian_dev_focus.off"]])])
    async def speaker(self, mode="toggle"):
        current = (self._last or {}).get("speaker_on")
        if current is None:
            current = bool(read_speaker_enabled(self._speaker_settings()))
        await self.set_speaker(self._flag(mode, current))
        await self._republish()

    @action("silence_call", "vitruvian_dev_focus.silence_call_action", icon="phone-off",
            short="vitruvian_dev_focus.silence_call")
    async def silence_call(self):
        await self.silence_ringer()
        await self._republish()

    @action("deep_focus", "vitruvian_dev_focus.deep_focus_action", icon="moon", short="vitruvian_dev_focus.deep_focus")
    async def deep_focus(self):
        return await self.apply_preset("deep_focus")

    @action("desk_ready", "vitruvian_dev_focus.desk_ready_action", icon="sun", short="vitruvian_dev_focus.desk_ready")
    async def desk_ready(self):
        return await self.apply_preset("desk_ready")

    # -- Routes (the widget's own buttons) ------------------------------------

    def routes(self):
        return [("POST", "inhibit", self.inhibit_route), ("POST", "speaker", self.speaker_route),
                ("POST", "call", self.call_route), ("POST", "preset", self.preset_route),
                ("POST", "refresh", self.refresh_route)]

    async def _body(self, req):
        try:
            body = await req.json()
        except Exception:
            raise web.HTTPBadRequest()
        if not isinstance(body, dict):
            raise web.HTTPBadRequest()
        return body

    def _fail(self, e):
        return web.json_response({"ok": False, "error": str(e) or type(e).__name__}, status=502)

    async def inhibit_route(self, req):
        guard(req)
        body = await self._body(req)
        if not isinstance(body.get("enabled"), bool):
            raise web.HTTPBadRequest()
        try:
            await self.set_keep_awake(body["enabled"])
        except Exception as e:
            return self._fail(e)
        await self._republish()
        return web.json_response({"ok": True})

    async def speaker_route(self, req):
        guard(req)
        body = await self._body(req)
        if not isinstance(body.get("enabled"), bool):
            raise web.HTTPBadRequest()
        try:
            await self.set_speaker(body["enabled"])
        except Exception as e:
            return self._fail(e)
        await self._republish()
        return web.json_response({"ok": True})

    async def call_route(self, req):
        guard(req)
        body = await self._body(req)
        if body.get("action", "silence") != "silence":
            raise web.HTTPBadRequest()
        try:
            await self.silence_ringer()
        except Exception as e:
            return self._fail(e)
        await self._republish()
        return web.json_response({"ok": True})

    async def preset_route(self, req):
        guard(req)
        body = await self._body(req)
        if body.get("name") not in PRESETS:
            raise web.HTTPBadRequest()
        result = await self.apply_preset(body["name"])
        return web.json_response({"ok": not result["errors"], "errors": result["errors"]})

    async def refresh_route(self, req):
        guard(req)
        await self._republish()
        return web.json_response({"ok": True})
