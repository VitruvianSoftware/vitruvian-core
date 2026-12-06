import asyncio
import os
import subprocess

import psutil


def _running_apps():
    names = set()
    for p in psutil.process_iter(["name", "exe"]):
        name = (p.info.get("name") or "").strip().lower()
        if name:
            names.add(name)
        exe = (p.info.get("exe") or "").strip()
        if exe:
            names.add(os.path.basename(exe).lower())
    return names


def _osascript(script: str, *args: str) -> str:
    res = subprocess.run(
        ["/usr/bin/osascript", "-e", script, *args],
        capture_output=True,
        text=True,
        timeout=4,
    )
    if res.returncode != 0:
        return ""
    return (res.stdout or "").strip()


def _query_app(app_name: str):
    if app_name == "Spotify":
        raw = _osascript(
            'tell application "Spotify"\n'
            '  set st to (player state as string)\n'
            '  if st is "stopped" then return ""\n'
            '  set t to name of current track\n'
            '  set a to artist of current track\n'
            '  set pos to (player position as string)\n'
            '  set durMs to ((duration of current track) as string)\n'
            '  set artUrl to artwork url of current track\n'
            '  return st & linefeed & t & linefeed & a & linefeed & pos & linefeed & durMs & linefeed & artUrl\n'
            "end tell"
        )
        lines = raw.splitlines()
        if len(lines) < 5:
            return None
        try:
            dur = max(float(lines[4]) / 1000.0, 0.0)
        except ValueError:
            dur = 0.0
        try:
            pos = max(float(lines[3]), 0.0)
        except ValueError:
            pos = 0.0
        return {
            "title": lines[1],
            "artist": lines[2],
            "playing": lines[0].lower() == "playing",
            "pos": pos,
            "dur": dur,
            "art": lines[5] if len(lines) > 5 else "",
            "app": "spotify",
        }

    if app_name == "Music":
        raw = _osascript(
            'tell application "Music"\n'
            '  set st to (player state as string)\n'
            '  if st is "stopped" then return ""\n'
            '  set t to name of current track\n'
            '  set a to artist of current track\n'
            '  set pos to (player position as string)\n'
            '  set dur to ((duration of current track) as string)\n'
            '  return st & linefeed & t & linefeed & a & linefeed & pos & linefeed & dur\n'
            "end tell"
        )
        lines = raw.splitlines()
        if len(lines) < 5:
            return None
        try:
            dur = max(float(lines[4]), 0.0)
        except ValueError:
            dur = 0.0
        try:
            pos = max(float(lines[3]), 0.0)
        except ValueError:
            pos = 0.0
        return {
            "title": lines[1],
            "artist": lines[2],
            "playing": lines[0].lower() == "playing",
            "pos": pos,
            "dur": dur,
            "art": "",
            "app": "music",
        }
    return None


def _control_sync(app_name: str, verb: str, value=None):
    if verb == "seek":
        sec = max(float(value or 0), 0.0)
        _osascript(f'tell application "{app_name}" to set player position to {sec}')
        return
    cmd = {
        "toggle": "playpause",
        "next": "next track",
        "prev": "previous track",
    }.get(verb)
    if cmd:
        _osascript(f'tell application "{app_name}" to {cmd}')


class Backend:
    def __init__(self, http=None):
        self.http = http
        self.art_cache = (None, None)

    def reset(self):
        pass

    def _pick_sync(self, prefer):
        running = _running_apps()
        candidates = [
            app
            for app in ("Spotify", "Music")
            if app.lower() in running
        ]
        if not candidates:
            return None
        prefer = (prefer or "").lower()
        states = []
        for idx, app in enumerate(candidates):
            state = _query_app(app)
            if not state:
                continue
            wanted = bool(prefer) and prefer in app.lower()
            states.append((not wanted, not state["playing"], idx, state))
        if not states:
            return None
        states.sort(key=lambda item: item[:3])
        return states[0][3]

    async def read(self, prefer):
        return await asyncio.to_thread(self._pick_sync, prefer)

    async def art(self, prefer):
        state = await self.read(prefer)
        url = state and state.get("art")
        if not url or self.http is None:
            return None
        if self.art_cache[0] == url:
            return self.art_cache[1]
        data = None
        content_type = "image/jpeg"
        try:
            async with self.http.get(url) as r:
                if r.status == 200:
                    data = await r.read()
                    ct = (r.headers.get("Content-Type") or "").split(";")[0].strip().lower()
                    if ct.startswith("image/"):
                        content_type = ct
        except Exception:
            data = None
        result = (data, content_type) if data else None
        self.art_cache = (url, result)
        return result

    async def _act(self, prefer, verb, value=None):
        state = await self.read(prefer)
        if not state:
            return
        app_name = "Spotify" if state["app"] == "spotify" else "Music"
        await asyncio.to_thread(_control_sync, app_name, verb, value)

    async def toggle(self, prefer):
        await self._act(prefer, "toggle")

    async def next(self, prefer):
        await self._act(prefer, "next")

    async def prev(self, prefer):
        await self._act(prefer, "prev")

    async def seek(self, prefer, pos):
        await self._act(prefer, "seek", pos)
