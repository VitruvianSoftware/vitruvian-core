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

"""Standalone Vitruvian AI Telemetry widget backed by //packages/agent-telemetry."""

import asyncio
from datetime import datetime
import json
import os
from pathlib import Path
import time

from aiohttp import web

from dashhub.api import Plugin, field

BUNDLE_IDS = (
    "com.vitruviansoftware.vitruvian",
    "com.vitruviansoftware.vitruvian.dev",
)
HELPER_TIMEOUT = 25


def _epoch(value):
    if value is None or isinstance(value, bool):
        return 0
    if isinstance(value, (int, float)):
        return int(value) if value > 0 else 0
    try:
        ts = int(datetime.fromisoformat(str(value).replace("Z", "+00:00")).timestamp())
        return ts if ts > 0 else 0
    except ValueError:
        return 0


def helper_binary():
    override = os.environ.get("VITRUVIAN_TELEMETRY_BIN", "").strip()
    if override and os.path.isfile(override) and os.access(override, os.X_OK):
        return override
    bundle = os.environ.get("DASHHUB_BUNDLE", "").strip()
    if bundle:
        candidate = Path(bundle).parent / "bin" / "vitruvian-telemetry"
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return str(candidate)
    return None


def snapshot_candidates(home=None):
    override = os.environ.get("VITRUVIAN_AGENT_TELEMETRY_FILE", "").strip()
    if override:
        return [Path(override)]
    base_home = Path(home) if home is not None else Path.home()
    return [
        base_home / "Library" / "Application Support" / bid / "agent-telemetry.json"
        for bid in BUNDLE_IDS
    ]


def read_snapshot_file(max_age=None, home=None, now=None):
    current = time.time() if now is None else now
    newest = None
    newest_ts = -1
    for path in snapshot_candidates(home=home):
        try:
            raw = json.loads(path.read_text("utf-8"))
        except (OSError, ValueError):
            continue
        if not isinstance(raw, dict) or raw.get("version") != 1:
            continue
        ts = _epoch(raw.get("updatedAt"))
        if max_age is not None and (ts <= 0 or current - ts > max_age):
            continue
        if ts >= newest_ts:
            newest_ts = ts
            newest = raw
    return newest


def normalize_snapshot(raw):
    if not isinstance(raw, dict):
        return None
    providers_out = []
    for p in raw.get("providers") or []:
        if not isinstance(p, dict):
            continue
        pid = str(p.get("id") or "").strip()
        if not pid:
            continue
        windows_out = []
        for w in p.get("windows") or []:
            if not isinstance(w, dict):
                continue
            used = w.get("usedPercent")
            if not isinstance(used, (int, float)) or isinstance(used, bool):
                continue
            used_pct = max(0.0, min(100.0, float(used)))
            windows_out.append({
                "id": str(w.get("id") or ""),
                "label": str(w.get("label") or ""),
                "shortLabel": str(w.get("shortLabel") or w.get("label") or ""),
                "kind": str(w.get("kind") or "other"),
                "minutes": w.get("minutes"),
                "scope": w.get("scope"),
                "usedPercent": round(used_pct),
                "remainingPercent": round(100.0 - used_pct),
                "resets_at": _epoch(w.get("resetsAt")),
            })
        entry = {
            "id": pid,
            "displayName": str(p.get("displayName") or pid.title()),
            "plan": p.get("plan"),
            "last_active_at": _epoch(p.get("lastActiveAt")),
            "windows": windows_out,
            "spend": p.get("spend"),
            "statusNote": p.get("statusNote"),
        }
        if isinstance(p.get("account"), str) and p["account"]:
            entry["account"] = p["account"]
        providers_out.append(entry)
    return {
        "updated_at": _epoch(raw.get("updatedAt")),
        "source": str(raw.get("source") or "unknown"),
        "providers": providers_out,
        "spending": raw.get("spending"),
    }


class VitruvianTelemetry(Plugin):
    id = "vitruvian_telemetry"
    name = "vitruvian_telemetry.name"
    icon = "activity"
    description = "vitruvian_telemetry.description"
    category = "agents"
    interval = 30
    always = True
    widgets = [
        dict(
            type="vitruvian_telemetry.usage",
            may=[],
            label="vitruvian_telemetry.widget",
            icon="activity",
            w=4,
            h=4,
            fields=[
                field(
                    "mode",
                    "vitruvian_telemetry.display_mode",
                    kind="select",
                    default="remaining",
                    choices=[
                        ["remaining", "vitruvian_telemetry.remaining"],
                        ["used", "vitruvian_telemetry.used"],
                    ],
                ),
                field(
                    "only",
                    "vitruvian_telemetry.providers_shown",
                    kind="select",
                    default="all",
                    choices=[
                        ["all", "vitruvian_telemetry.all_providers"],
                        ["claude", "Claude"],
                        ["antigravity", "Antigravity"],
                        ["codex", "Codex"],
                        ["opencode", "OpenCode"],
                        ["copilot", "GitHub Copilot"],
                    ],
                ),
            ],
        ),
    ]

    async def start(self):
        self._last = None

    def routes(self):
        return [("POST", "refresh", self.refresh_route)]

    def redact(self, key, value):
        if key != self.id or not isinstance(value, dict):
            return value
        providers = []
        for p in value.get("providers") or []:
            if isinstance(p, dict):
                providers.append({k: v for k, v in p.items() if k != "account"})
        return {**value, "providers": providers}

    async def _run_helper(self, live=False):
        exe = helper_binary()
        if not exe:
            return None
        args = ["snapshot", "--live"] if live else ["snapshot", "--max-age", "300"]
        proc = await asyncio.create_subprocess_exec(
            exe,
            *args,
            stdin=asyncio.subprocess.DEVNULL,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
        )
        try:
            stdout, _ = await asyncio.wait_for(proc.communicate(), timeout=HELPER_TIMEOUT)
        except asyncio.TimeoutError:
            proc.kill()
            await proc.wait()
            return None
        if proc.returncode != 0 or not stdout:
            return None
        try:
            return json.loads(stdout.decode("utf-8", "replace"))
        except ValueError:
            return None

    async def _fetch(self, live=False):
        raw = await self._run_helper(live=live)
        if raw is None:
            raw = await asyncio.to_thread(read_snapshot_file, None)
        return normalize_snapshot(raw)

    async def poll(self):
        state = await self._fetch(live=False)
        if state and state != self._last:
            self._last = state
            self.publish(state)

    async def refresh_route(self, req):
        origin = req.headers.get("Origin")
        if origin and origin != f"http://{req.host}":
            raise web.HTTPForbidden()
        if req.get("role") == "view":
            raise web.HTTPForbidden()
        state = await self._fetch(live=True)
        if state:
            self._last = state
            self.publish(state)
        return web.json_response({"ok": bool(state)})
