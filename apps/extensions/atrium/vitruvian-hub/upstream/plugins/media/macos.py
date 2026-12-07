"""Public AppleScript integration for running Music and Spotify apps only."""
import asyncio
import math
import tempfile
import io
from pathlib import Path
from PIL import Image, UnidentifiedImageError
import subprocess
import time
from urllib.parse import urlparse

import objc
from AppKit import NSWorkspace

from dashhub.macos.builtin import _script

PLAYERS = {"Music": "com.apple.Music", "Spotify": "com.spotify.client"}
SEPARATOR = chr(31)


def running():
    with objc.autorelease_pool():
        bundles = {str(app.bundleIdentifier() or "") for app in NSWorkspace.sharedWorkspace().runningApplications()}
    return [name for name, bundle in PLAYERS.items() if bundle in bundles]


def tell(name, script):
    if name not in running():
        raise RuntimeError("The selected media player is not running")
    return _script(f'tell application id "{PLAYERS[name]}"\n{script}\nend tell')


def parse(name, answer):
    parts = answer.split(SEPARATOR)
    if len(parts) != 6 or parts[0] not in ("playing", "paused"):
        return None
    state, title, artist, duration, position, art = parts
    try:
        dur, pos = float(duration.replace(",", ".")), float(position.replace(",", "."))
        if not math.isfinite(dur) or not math.isfinite(pos):
            return None
    except ValueError:
        return None
    if name == "Spotify":
        dur /= 1000
    return {"title":title,"artist":artist,"playing":state == "playing","dur":max(0,dur),
            "pos":max(0,pos),"app":name,"art_url":art}


def read_player(name):
    art = 'set cover to artwork url of tr' if name == "Spotify" else 'set cover to ""'
    return parse(name, tell(name, f"""
if player state is stopped then return ""
set tr to current track
set sep to ASCII character 31
{art}
return (player state as text) & sep & (name of tr as text) & sep & (artist of tr as text) & sep & (duration of tr as text) & sep & (player position as text) & sep & cover
"""))


def music_artwork():
    """Read the current track's public artwork property into a private temp file."""
    if "Music" not in running():
        return None
    with tempfile.TemporaryDirectory(prefix="dashhub-art-") as tmp:
        path = Path(tmp) / "cover"
        script = """
on run argv
    tell application id "com.apple.Music"
        if player state is stopped then return ""
        if (count of artworks of current track) is 0 then return ""
        set imageData to raw data of artwork 1 of current track
    end tell
    set f to open for access (POSIX file (item 1 of argv)) with write permission
    try
        set eof f to 0
        write imageData to f
        close access f
    on error messageText number errorNumber
        try
            close access f
        end try
        error messageText number errorNumber
    end try
    return "ok"
end run
"""
        try:
            result = subprocess.run(["/usr/bin/osascript", "-e", script, str(path)],
                                    capture_output=True, text=True, timeout=10)
            if result.returncode or not path.is_file() or path.stat().st_size > 20_000_000:
                return None
            with Image.open(path) as image:
                if image.width * image.height > 25_000_000:
                    return None
                image.thumbnail((600, 600))
                out = io.BytesIO()
                image.convert("RGB").save(out, "JPEG", quality=85)
                data = out.getvalue()
                return (data, "image/jpeg") if data else None
        except (OSError, ValueError, UnidentifiedImageError, subprocess.SubprocessError, Image.DecompressionBombError):
            return None


class Backend:
    def __init__(self, http):
        self.http = http
        self.last = None
        self.last_at = 0
        self.prefer = None
        self.lock = asyncio.Lock()
        self.blocked = {}
        self.art_cache = (None, None)

    def reset(self):
        self.last = None
        self.last_at = 0

    async def read(self, prefer):
        async with self.lock:
            now = time.monotonic()
            if now - self.last_at < 1 and self.prefer == prefer:
                return self.last
            names = await asyncio.to_thread(running)
            candidates, errors = [], []
            for name in names:
                if self.blocked.get(name, 0) > now:
                    continue
                try:
                    state = await asyncio.to_thread(read_player, name)
                    if state:
                        candidates.append(state)
                except (OSError, RuntimeError, subprocess.SubprocessError) as error:
                    self.blocked[name] = now + 60
                    errors.append(error)
            self.last_at, self.prefer = now, prefer
            preferred = str(prefer or "").lower()
            self.last = min(candidates, key=lambda x:(not x["playing"], x["app"].lower() != preferred), default=None)
            if not self.last and errors:
                raise RuntimeError("Allow Music or Spotify control in macOS Privacy & Security > Automation") from None
            return self.last

    async def art(self, prefer):
        state = await self.read(prefer)
        if state and state.get("app") == "Music":
            key = (state["title"], state["artist"], state["dur"])
            if self.art_cache[0] != key:
                self.art_cache = (key, await asyncio.to_thread(music_artwork))
            return self.art_cache[1]
        url = (state or {}).get("art_url") or ""
        parsed = urlparse(url)
        if parsed.scheme != "https" or parsed.hostname not in ("i.scdn.co", "image-cdn-ak.spotifycdn.com"):
            return None
        try:
            async with self.http.get(url, allow_redirects=False) as response:
                kind = response.headers.get("Content-Type","").split(";")[0]
                if response.status != 200 or kind not in ("image/jpeg","image/png","image/webp"):
                    return None
                data = bytearray()
                async for chunk in response.content.iter_chunked(65536):
                    data.extend(chunk)
                    if len(data) > 2_000_000:
                        return None
                return (bytes(data), kind) if data else None
        except (OSError, asyncio.TimeoutError):
            return None

    async def _action(self, prefer, script):
        state = await self.read(prefer)
        if not state:
            raise RuntimeError("No compatible media player is available")
        await asyncio.to_thread(tell, state["app"], script)
        self.reset()

    async def toggle(self, prefer):
        await self._action(prefer, "playpause")

    async def stop(self, prefer):
        # Spotify exposes pause, not a stop command. Music has a real stop.
        state = await self.read(prefer)
        if not state:
            raise RuntimeError("No compatible media player is available")
        await asyncio.to_thread(tell, state["app"], "stop" if state["app"] == "Music" else "pause")
        self.reset()

    async def next(self, prefer):
        await self._action(prefer, "next track")

    async def prev(self, prefer):
        await self._action(prefer, "previous track")

    async def seek(self, prefer, pos):
        seconds = float(pos)
        if not math.isfinite(seconds):
            raise ValueError("Invalid playback position")
        await self._action(prefer, f"set player position to {max(0, seconds):.3f}")
