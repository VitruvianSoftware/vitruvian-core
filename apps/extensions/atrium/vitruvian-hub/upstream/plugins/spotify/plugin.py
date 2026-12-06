import asyncio
import base64
import hashlib
import html
import json
import math
import secrets
import time
from urllib.parse import urlencode

import aiohttp
from aiohttp import web

from dashhub.api import Plugin, action, control, field, player, slider
from dashhub.paths import read_json, write_json

API = "https://api.spotify.com/v1"
ACCOUNTS = "https://accounts.spotify.com"
SCOPES = " ".join(
    [
        "user-read-playback-state",
        "user-modify-playback-state",
        "user-library-read",
        "user-library-modify",
        "playlist-read-private",
        "playlist-modify-public",
        "playlist-modify-private",
    ]
)
LOCAL = {"127.0.0.1", "::1"}
REPEAT = {"off": "context", "context": "track", "track": "off"}
MESSAGES = {
    "setup": "spotify.create_an_app",
    "signed_out": "spotify.open_login_to_sign_in",
    "offline": "spotify.spotify_isnt_answering",
    "rate": "spotify.spotify_asks_to_slow_down",
    "premium": "spotify.this_needs_premium",
    "no_device": "spotify.no_active_device",
    "volume": "spotify.device_has_no_volume_control",
    "refused": "spotify.spotify_refused",
}
REASONS = {
    "PREMIUM_REQUIRED": "premium",
    "NO_ACTIVE_DEVICE": "no_device",
    "VOLUME_CONTROL_DISALLOW": "volume",
}
PLAYLIST = field(
    "playlist", "spotify.playlist", kind="remote", url="/p/spotify/playlists"
)
DEVICE = field("device", "spotify.device", kind="remote", url="/p/spotify/devices")


class SpotifyError(Exception):
    def __init__(self, problem, message):
        super().__init__(message)
        self.problem = problem


class Spotify(Plugin):
    id = "spotify"
    opt_in = True
    name = "spotify.name"
    description = "spotify.description"
    icon = "music"
    interval = 5
    settings = [field("client_id", "spotify.client_id", help="spotify.client_id_help")]
    presets = [slider("spotify.spotify_volume", "volume", "spotify.volume")]
    widgets = [
        player(
            "spotify.player",
            "spotify.player",
            may=[
                "spotify.toggle",
                "spotify.next",
                "spotify.prev",
                "spotify.seek",
                "spotify.like",
            ],
        )
    ]
    extends = ["media.player"]

    async def start(self):
        self.file = self.data_dir / "spotify.token.json"
        self.tokens = read_json(self.file, None)
        self.pending = {}
        self.lock = asyncio.Lock()
        self.until = 0
        self.progress = {"key": None, "pos": 0, "at": 0, "playing": False}
        self.player = self.liked = self.premium = None
        self.problem = self.message = None

    def status(self):
        if not self.config.get("client_id"):
            return self._message("setup")
        if not self.tokens:
            return self._message("signed_out")
        if self.problem == "rate":
            return self._message("rate")
        if self.problem:
            return self.message
        return self.t("spotify.signed_in", logout=self._url("logout"))

    def _url(self, name):
        return f"http://127.0.0.1:{self.host.settings['port']}/p/spotify/{name}"

    def _message(self, problem, code=0):
        return self.t(
            MESSAGES[problem],
            uri=self._url("callback"),
            login=self._url("login"),
            n=max(1, math.ceil(self.until - time.monotonic())),
            code=code,
        )

    def _error(self, problem, code=0):
        return SpotifyError(problem, self._message(problem, code))

    # Web API

    async def _send(self, method, url, **kw):
        if time.monotonic() < self.until:
            raise self._error("rate")
        try:
            async with self.http.request(method, url, **kw) as r:
                status, wait, text = (
                    r.status,
                    r.headers.get("Retry-After", ""),
                    await r.text(),
                )
        except (aiohttp.ClientError, asyncio.TimeoutError):
            raise self._error("offline") from None
        if status == 429:
            self.until = time.monotonic() + (int(wait) if wait.isdigit() else 5)
            raise self._error("rate")
        try:
            body = json.loads(text) if text else None
        except ValueError:
            body = None
        return status, body

    async def _grant(self, **form):
        status, body = await self._send(
            "POST",
            ACCOUNTS + "/api/token",
            data={**form, "client_id": self.config.get("client_id")},
        )
        if status != 200 or not isinstance(body, dict) or "access_token" not in body:
            if form["grant_type"] == "refresh_token" and status in (400, 401):
                self._sign_out()
                raise self._error("signed_out")
            raise self._error("refused", status)
        old = (self.tokens or {}).get("refresh_token")
        self.tokens = {
            "access_token": body["access_token"],
            "refresh_token": body.get("refresh_token") or old,
            "expires_at": time.time() + int(body.get("expires_in") or 3600),
        }
        write_json(self.file, self.tokens)

    async def _token(self, failed=None):
        if not self.config.get("client_id"):
            raise self._error("setup")
        async with self.lock:
            if not self.tokens:
                raise self._error("signed_out")
            if (
                self.tokens["access_token"] == failed
                or self.tokens["expires_at"] < time.time() + 60
            ):
                await self._grant(
                    grant_type="refresh_token",
                    refresh_token=self.tokens["refresh_token"],
                )
            return self.tokens["access_token"]

    def _sign_out(self):
        self.tokens = None
        self.file.unlink(missing_ok=True)

    async def call(self, method, path, **kw):
        token = None
        for _ in range(2):
            token = await self._token(token)
            status, body = await self._send(
                method, API + path, headers={"Authorization": "Bearer " + token}, **kw
            )
            if status != 401:
                break
        else:
            self._sign_out()
            raise self._error("signed_out")
        if status >= 400:
            error = body.get("error") if isinstance(body, dict) else None
            reason = error.get("reason") if isinstance(error, dict) else None
            problem = REASONS.get(reason) or (
                "no_device"
                if status == 404 and path.startswith("/me/player")
                else "refused"
            )
            if problem == "premium":
                self.premium = False
            raise self._error(problem, status)
        return body

    async def _player(self, method, path, **kw):
        await self.call(method, "/me/player" + path, **kw)
        self.premium = True

    # State

    async def poll(self):
        try:
            player = await self.call("GET", "/me/player")
            item = (player or {}).get("item") or {}
            uri = (
                item.get("uri")
                if item.get("type") == "track" and not item.get("is_local")
                else None
            )
            liked = (
                bool(
                    (
                        await self.call(
                            "GET", "/me/library/contains", params={"uris": uri}
                        )
                    )[0]
                )
                if uri
                else None
            )
        except SpotifyError as e:
            self.problem, self.message, self.player, self.liked = (
                e.problem,
                str(e),
                None,
                None,
            )
            return self._state()
        self.problem, self.player, self.liked = None, player, liked
        self._follow(player or {})
        return self._state()

    def _follow(self, player):
        pos, playing, old = (
            (player.get("progress_ms") or 0) / 1000,
            bool(player.get("is_playing")),
            self.progress,
        )
        key = ((player.get("item") or {}).get("uri"), playing)
        expected = old["pos"] + (time.time() - old["at"] if old["playing"] else 0)
        if key != old["key"] or abs(pos - expected) >= 1.5:
            self.progress = {
                "key": key,
                "pos": round(pos, 1),
                "at": round(time.time(), 2),
                "playing": playing,
            }

    def _state(self):
        ok = self.problem is None and bool(self.tokens)
        p = (self.player or {}) if ok else {}
        item, device = p.get("item") or {}, p.get("device") or {}
        volume = device.get("volume_percent")
        images = (item.get("album") or {}).get("images") or []
        return {
            "connected": ok,
            "playing": bool(p.get("is_playing")) if ok else None,
            "track": item.get("name"),
            "artist": ", ".join(a["name"] for a in item.get("artists") or []) or None,
            "album": (item.get("album") or {}).get("name"),
            "art": images[0].get("url") if images else None,
            "pos": self.progress["pos"] if item else None,
            "at": self.progress["at"] if item else None,
            "dur": (item.get("duration_ms") or 0) / 1000 if item else None,
            "liked": self.liked if ok else None,
            "shuffle": p.get("shuffle_state"),
            "repeat": p.get("repeat_state"),
            "device": device.get("name"),
            "volume": volume / 100
            if volume is not None and device.get("supports_volume", True)
            else None,
            "premium": self.premium,
        }

    def _track(self):
        item = (self.player or {}).get("item") or {}
        if item.get("type") != "track" or item.get("is_local"):
            raise ValueError(self.t("spotify.no_song_is_playing"))
        return item["uri"]

    # Routes

    def routes(self):
        return [
            ("GET", "login", self.login),
            ("GET", "callback", self.callback),
            ("GET", "logout", self.logout),
            ("GET", "playlists", self.playlists_route),
            ("GET", "devices", self.devices_route),
        ]

    def _page(self, text, status=200):
        return web.Response(
            text=f'<!doctype html><meta charset="utf-8"><title>DashHub</title>'
            f'<p style="font:16px system-ui">{html.escape(text)}</p>',
            content_type="text/html",
            status=status,
        )

    async def login(self, req):
        if req.remote not in LOCAL:
            raise web.HTTPForbidden()
        if not self.config.get("client_id"):
            return self._page(self._message("setup"), 400)
        verifier, state = secrets.token_urlsafe(64), secrets.token_urlsafe(16)
        self.pending = {state: verifier}
        challenge = (
            base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest())
            .rstrip(b"=")
            .decode()
        )
        raise web.HTTPFound(
            ACCOUNTS
            + "/authorize?"
            + urlencode(
                {
                    "client_id": self.config["client_id"],
                    "response_type": "code",
                    "redirect_uri": self._url("callback"),
                    "code_challenge_method": "S256",
                    "code_challenge": challenge,
                    "state": state,
                    "scope": SCOPES,
                }
            )
        )

    async def callback(self, req):
        if req.remote not in LOCAL:
            raise web.HTTPForbidden()
        verifier = self.pending.pop(req.query.get("state", ""), None)
        if verifier is None:
            return self._page(self.t("spotify.sign_in_expired"), 400)
        if not req.query.get("code"):
            return self._page(self.t("spotify.sign_in_canceled"), 400)
        try:
            await self._grant(
                grant_type="authorization_code",
                code=req.query["code"],
                redirect_uri=self._url("callback"),
                code_verifier=verifier,
            )
        except SpotifyError as e:
            return self._page(str(e), 502)
        self.problem = None
        self.refresh()
        return self._page(self.t("spotify.signed_in_close_tab"))

    async def logout(self, req):
        if req.remote not in LOCAL or req.headers.get("Sec-Fetch-Site", "none") not in (
            "none",
            "same-origin",
        ):
            raise web.HTTPForbidden()
        self._sign_out()
        self.problem, self.player, self.liked = "signed_out", None, None
        self.publish(self._state())
        return self._page(self.t("spotify.signed_out_close_tab"))

    async def playlists_route(self, req):
        if req.remote not in LOCAL:
            raise web.HTTPForbidden()
        out = []
        try:
            while True:
                page = await self.call(
                    "GET", "/me/playlists", params={"limit": 50, "offset": len(out)}
                )
                items = page.get("items") or []
                out += items
                if not items or not page.get("next"):
                    break
        except SpotifyError as e:
            raise web.HTTPServiceUnavailable(text=str(e))
        return web.json_response(
            [{"value": p["uri"], "label": p["name"]} for p in out if p]
        )

    async def devices_route(self, req):
        if req.remote not in LOCAL:
            raise web.HTTPForbidden()
        try:
            devices = (await self.call("GET", "/me/player/devices") or {}).get(
                "devices"
            ) or []
        except SpotifyError as e:
            raise web.HTTPServiceUnavailable(text=str(e))
        return web.json_response(
            [{"value": d["id"], "label": d["name"]} for d in devices if d.get("id")]
        )

    # Actions

    @action(
        "like",
        "spotify.like_or_unlike_the_song",
        icon="heart",
        short="spotify.like",
        active="spotify.liked",
    )
    async def like(self):
        await self.poll()
        uri = self._track()
        await self.call(
            "DELETE" if self.liked else "PUT", "/me/library", params={"uris": uri}
        )

    @action("playlist", "spotify.play_a_playlist", icon="music", fields=[PLAYLIST])
    async def playlist(self, playlist=""):
        if not playlist:
            raise ValueError(self.t("spotify.pick_a_playlist"))
        await self._player("PUT", "/play", json={"context_uri": playlist})

    @action("add", "spotify.add_the_song_to_a_playlist", icon="plus", fields=[PLAYLIST])
    async def add(self, playlist=""):
        if not playlist:
            raise ValueError(self.t("spotify.pick_a_playlist"))
        await self.call(
            "POST",
            f"/playlists/{playlist.rsplit(':', 1)[-1]}/items",
            json={"uris": [self._track()]},
        )

    @action(
        "shuffle",
        "spotify.turn_shuffle_on_or_off",
        icon="shuffle",
        short="spotify.shuffle",
        active="spotify.shuffle",
    )
    async def shuffle(self):
        on = (self.player or {}).get("shuffle_state")
        await self._player(
            "PUT", "/shuffle", params={"state": "false" if on else "true"}
        )

    @action("repeat", "spotify.change_the_repeat_mode", icon="repeat")
    async def repeat(self):
        await self._player(
            "PUT",
            "/repeat",
            params={
                "state": REPEAT.get((self.player or {}).get("repeat_state"), "context")
            },
        )

    @action("device", "spotify.play_on_a_device", icon="headphones", fields=[DEVICE])
    async def device(self, device=""):
        if not device:
            raise ValueError(self.t("spotify.pick_a_device"))
        await self._player("PUT", "", json={"device_ids": [device]})

    @action(
        "toggle",
        "spotify.play_or_pause",
        icon="play",
        icon_on="pause",
        active="spotify.playing",
    )
    async def toggle(self):
        await self._player(
            "PUT", "/pause" if (self.player or {}).get("is_playing") else "/play"
        )

    @action("next", "spotify.next_song", icon="next")
    async def next(self):
        await self._player("POST", "/next")

    @action("prev", "spotify.previous_song", icon="prev")
    async def prev(self):
        await self._player("POST", "/previous")

    @action(
        "seek",
        "spotify.go_to_a_position",
        icon="clock",
        fields=[field("pos", "spotify.position_in_seconds", kind="number", default=0)],
    )
    async def seek(self, pos=0):
        await self._player(
            "PUT", "/seek", params={"position_ms": round(max(float(pos), 0) * 1000)}
        )

    @control("volume", "spotify.spotify_volume", icon="volume", value="spotify.volume")
    async def volume(self, value):
        await self._player(
            "PUT", "/volume", params={"volume_percent": round(value * 100)}
        )
