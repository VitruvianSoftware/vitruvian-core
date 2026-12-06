import asyncio
import json
import os
import re
import struct
import sys
import time
import uuid
from pathlib import Path

from dashhub import i18n

LOCALES = Path(__file__).parent / "locales"
REDIRECT = "http://localhost"
TOKEN_URL = "https://discord.com/api/oauth2/token"
BASE = ["identify", "rpc"]
NOTIFS = "rpc.notifications.read"
MESSAGES = "messages.read"
VOICE_EVENTS = [
    "VOICE_STATE_CREATE",
    "VOICE_STATE_UPDATE",
    "VOICE_STATE_DELETE",
    "SPEAKING_START",
    "SPEAKING_STOP",
]
MESSAGE_EVENTS = ["MESSAGE_CREATE", "MESSAGE_UPDATE", "MESSAGE_DELETE"]
KEEP = 40


def media_preview(url, width, height, limit=480):
    if not url:
        return None
    if width and height:
        scale = min(1, limit / width)
        size = f"&width={max(1, round(width * scale))}&height={max(1, round(height * scale))}"
    else:
        size = ""
    return f"{url}{'&' if '?' in url else '?'}format=webp{size}"


def avatar_url(user):
    return (
        f"https://cdn.discordapp.com/avatars/{user['id']}/{user['avatar']}.png?size=64"
        if user.get("avatar")
        else None
    )


def ipc_paths():
    if sys.platform == "win32":
        return [rf"\\.\pipe\discord-ipc-{i}" for i in range(10)]
    xdg = os.environ.get("XDG_RUNTIME_DIR")
    candidates = (
        [xdg] + [os.environ.get(k) for k in ("TMPDIR", "TMP", "TEMP")] + ["/tmp"]
    )
    folders = [next((d for d in candidates if d and os.path.isdir(d)), "/tmp")]
    if xdg:
        folders += [
            os.path.join(xdg, "snap.discord"),
            os.path.join(xdg, "app", "com.discordapp.Discord"),
        ]
    return [
        os.path.join(folder, f"discord-ipc-{i}")
        for folder in folders
        for i in range(10)
    ]


class Discord:
    def __init__(self, path, http, on_change, on_notification):
        self.path = path
        self.http = http
        self.on_change = on_change
        self.on_notification = on_notification
        self.creds = {"client_id": "", "client_secret": ""}
        try:
            self.creds["token"] = json.loads(path.read_text("utf-8"))
        except (OSError, ValueError):
            pass
        self.state = {
            "status": "no_app",
            "mute": False,
            "deaf": False,
            "ptt": False,
            "input": 100,
            "output": 100,
            "channel": None,
            "members": [],
            "channels": {},
            "messages": False,
        }
        self.transport = None
        self.pending = {}
        self.channel_id = None
        self.guild_id = None
        self.me = {}
        self.watched = set()
        self.subscribed = set()
        self.restart = asyncio.Event()

    def _save(self):
        self.path.write_text(json.dumps(self.creds.get("token") or {}), "utf-8")

    def configured(self):
        return bool(self.creds.get("client_id") and self.creds.get("client_secret"))

    def configure(self, client_id, client_secret):
        client_id, client_secret = (
            (client_id or "").strip(),
            (client_secret or "").strip(),
        )
        if (client_id, client_secret) == (
            self.creds["client_id"],
            self.creds["client_secret"],
        ):
            return
        if self.creds["client_id"] and client_id != self.creds["client_id"]:
            self.creds.pop("token", None)
        self.creds.update(client_id=client_id, client_secret=client_secret)
        self.reconnect()

    def reconnect(self):
        self.restart.set()
        if self.transport:
            self.transport.close()

    def _set(self, **changes):
        self.state.update(changes)
        self.on_change()

    def scopes(self):
        return (self.creds.get("token") or {}).get("scope", "").split()

    async def run(self):
        while True:
            self.restart.clear()
            if not self.configured():
                self._set(status="no_app")
                await self.restart.wait()
                continue
            try:
                self._set(status="connecting", error=None)
                await self._session()
                self._set(status="closed")
            except Exception as e:
                self._set(status="error", error=str(e) or type(e).__name__)
            finally:
                if self.transport:
                    self.transport.close()
                self.transport = None
                self.channel_id = None
                self.subscribed = set()
                for fut in self.pending.values():
                    fut.cancel()
                self.pending.clear()
                self._set(channel=None, members=[])
            try:
                await asyncio.wait_for(self.restart.wait(), 10)
            except asyncio.TimeoutError:
                pass

    async def _session(self):
        loop = asyncio.get_running_loop()
        reader = asyncio.StreamReader()
        for path in ipc_paths():
            try:
                if sys.platform == "win32":
                    self.transport, _ = await loop.create_pipe_connection(
                        lambda: asyncio.StreamReaderProtocol(reader), path
                    )
                else:
                    reader, writer = await asyncio.open_unix_connection(path)
                    self.transport = writer.transport
                break
            except OSError:
                continue
        else:
            raise RuntimeError(i18n.t("discord.discord_is_not_running", LOCALES))
        self._send(0, {"v": 1, "client_id": self.creds["client_id"]})
        op, msg = await self._read(reader)
        if op == 2:
            raise RuntimeError(
                msg.get(
                    "message", i18n.t("discord.connection_refused_by_discord", LOCALES)
                )
            )
        reading = asyncio.create_task(self._read_loop(reader))
        try:
            user = self.me = await self._auth()
            for evt in (
                "VOICE_SETTINGS_UPDATE",
                "VOICE_CHANNEL_SELECT",
                "NOTIFICATION_CREATE",
            ):
                try:
                    await self.cmd("SUBSCRIBE", evt=evt)
                except Exception:
                    pass
            self._voice(await self.cmd("GET_VOICE_SETTINGS"), quiet=True)
            self._set(
                status="ready",
                user=user.get("global_name") or user.get("username"),
                user_id=user.get("id"),
                messages=MESSAGES in self.scopes(),
            )
            await self._channel()
            await self.watch(self.watched)
            await reading
        finally:
            reading.cancel()

    def _send(self, op, payload):
        data = json.dumps(payload).encode()
        self.transport.write(struct.pack("<II", op, len(data)) + data)

    async def _read(self, reader):
        op, length = struct.unpack("<II", await reader.readexactly(8))
        return op, json.loads(await reader.readexactly(length))

    async def _read_loop(self, reader):
        while True:
            try:
                op, msg = await self._read(reader)
            except (asyncio.IncompleteReadError, OSError):
                return
            if op == 3:
                self._send(4, msg)
            elif op == 2:
                return
            elif op == 1:
                fut = self.pending.pop(msg.get("nonce"), None)
                if fut and not fut.done():
                    if msg.get("evt") == "ERROR":
                        fut.set_exception(
                            RuntimeError(
                                msg["data"].get(
                                    "message", i18n.t("discord.discord_error", LOCALES)
                                )
                            )
                        )
                    else:
                        fut.set_result(msg.get("data"))
                elif msg.get("cmd") == "DISPATCH":
                    try:
                        self._event(msg.get("evt"), msg.get("data") or {})
                    except Exception as e:
                        print("discord: unreadable event:", repr(e), flush=True)

    async def cmd(self, name, args=None, evt=None, timeout=15):
        if not self.transport:
            raise RuntimeError(i18n.t("discord.discord_is_not_connected", LOCALES))
        nonce = str(uuid.uuid4())
        fut = asyncio.get_running_loop().create_future()
        self.pending[nonce] = fut
        payload = {"cmd": name, "args": args or {}, "nonce": nonce}
        if evt:
            payload["evt"] = evt
        self._send(1, payload)
        return await asyncio.wait_for(fut, timeout)

    async def _token(self, **fields):
        data = {
            "client_id": self.creds["client_id"],
            "client_secret": self.creds["client_secret"],
            **fields,
        }
        async with self.http.post(TOKEN_URL, data=data) as r:
            tok = await r.json()
        if "access_token" not in tok:
            raise RuntimeError(
                tok.get("error_description")
                or tok.get("error")
                or i18n.t("discord.token_refused", LOCALES)
            )
        tok["expires_at"] = time.time() + tok.get("expires_in", 0)
        self.creds["token"] = tok
        self._save()
        return tok

    async def _authorize(self, scopes):
        grant = await self.cmd(
            "AUTHORIZE",
            {"client_id": self.creds["client_id"], "scopes": scopes},
            timeout=120,
        )
        return await self._token(
            grant_type="authorization_code", code=grant["code"], redirect_uri=REDIRECT
        )

    async def _auth(self):
        tok = self.creds.get("token")
        if (
            tok
            and self.watched
            and MESSAGES not in self.scopes()
            and not tok.get("asked_messages")
        ):
            self._set(status="need_auth")
            try:
                tok = await self._authorize(BASE + [NOTIFS, MESSAGES])
            except Exception:
                pass
            tok["asked_messages"] = True
            self._save()
        if tok:
            try:
                if tok["expires_at"] - time.time() < 86400:
                    keep = tok.get("asked_messages")
                    tok = await self._token(
                        grant_type="refresh_token", refresh_token=tok["refresh_token"]
                    )
                    if keep:
                        tok["asked_messages"] = True
                        self._save()
                return (
                    await self.cmd(
                        "AUTHENTICATE", {"access_token": tok["access_token"]}
                    )
                )["user"]
            except Exception:
                pass
        self._set(status="need_auth")
        error = None
        wanted = [BASE + [NOTIFS, MESSAGES]] if self.watched else []
        for scopes in wanted + [BASE + [NOTIFS], BASE]:
            try:
                tok = await self._authorize(scopes)
                break
            except Exception as e:
                error = e
        else:
            raise error
        return (await self.cmd("AUTHENTICATE", {"access_token": tok["access_token"]}))[
            "user"
        ]

    def _voice(self, settings, quiet=False):
        changes = {
            "mute": settings.get("mute", False),
            "deaf": settings.get("deaf", False),
        }
        if "mode" in settings:
            changes["ptt"] = settings["mode"].get("type") == "PUSH_TO_TALK"
        for side in ("input", "output"):
            if isinstance(settings.get(side), dict) and "volume" in settings[side]:
                changes[side] = round(settings[side]["volume"])
        self.state.update(changes)
        if not quiet:
            self.on_change()

    @staticmethod
    def _member(v):
        u, vs = v["user"], v.get("voice_state", {})
        return {
            "id": u["id"],
            "name": v.get("nick") or u.get("global_name") or u.get("username"),
            "avatar": avatar_url(u),
            "mute": bool(vs.get("mute") or vs.get("self_mute")),
            "deaf": bool(vs.get("deaf") or vs.get("self_deaf")),
            "local_mute": bool(v.get("mute")),
            "volume": round(v.get("volume", 100)),
            "speaking": False,
        }

    async def _channel(self):
        chan = await self.cmd("GET_SELECTED_VOICE_CHANNEL")
        new_id = chan["id"] if chan else None
        if new_id != self.channel_id:
            for cid, verb in ((self.channel_id, "UNSUBSCRIBE"), (new_id, "SUBSCRIBE")):
                for evt in VOICE_EVENTS if cid else []:
                    try:
                        await self.cmd(verb, {"channel_id": cid}, evt=evt)
                    except Exception:
                        pass
            self.channel_id = new_id
        self.guild_id = chan.get("guild_id") if chan else None
        members = (
            [self._member(v) for v in chan.get("voice_states", [])] if chan else []
        )
        if (
            chan
            and self.me.get("id")
            and all(m["id"] != self.me["id"] for m in members)
        ):
            members.append(self._member({"user": self.me}))
        self._set(channel=(chan.get("name") or "") if chan else None, members=members)

    @staticmethod
    def _message(m):
        author = m.get("author") or {}
        names = {
            u.get("id"): u.get("global_name") or u.get("username")
            for u in m.get("mentions") or []
        }
        text = m.get("content") or ""
        text = re.sub(
            r"<@!?(\d+)>",
            lambda x: (
                "@" + (names.get(x.group(1)) or i18n.t("discord.someone", LOCALES))
            ),
            text,
        )
        text = re.sub(r"<a?:(\w+):\d+>", r":\1:", text)
        text = re.sub(r"<#\d+>", i18n.t("discord.channel_text", LOCALES), text)
        files = []
        for a in m.get("attachments") or []:
            kind = (a.get("content_type") or "").split("/")[0]
            files.append(
                {
                    "kind": kind if kind in ("image", "video") else "file",
                    "name": a.get("filename"),
                    "url": a.get("url"),
                    "preview": media_preview(
                        a.get("proxy_url"), a.get("width"), a.get("height")
                    ),
                }
            )
        embeds = []
        for e in m.get("embeds") or []:
            picture = e.get("thumbnail") or e.get("image") or {}
            embeds.append(
                {
                    "site": (e.get("provider") or {}).get("name")
                    or (e.get("author") or {}).get("name"),
                    "title": e.get("title"),
                    "text": (e.get("description") or "")[:300],
                    "url": e.get("url"),
                    "video": bool(e.get("video")),
                    "image": media_preview(
                        picture.get("proxy_url"),
                        picture.get("width"),
                        picture.get("height"),
                    ),
                    "fields": [
                        {"name": f.get("name"), "value": (f.get("value") or "")[:120]}
                        for f in (e.get("fields") or [])[:4]
                    ],
                }
            )
        return {
            "id": m.get("id"),
            "author": m.get("nick")
            or author.get("global_name")
            or author.get("username")
            or "?",
            "avatar": avatar_url(author) if author.get("id") else None,
            "text": text[:600],
            "time": m.get("timestamp"),
            "files": files,
            "embeds": embeds,
        }

    async def watch(self, channel_ids):
        self.watched = set(channel_ids)
        if not self.transport or self.state["status"] != "ready":
            return
        tok = self.creds.get("token") or {}
        if (
            self.watched
            and MESSAGES not in self.scopes()
            and not tok.get("asked_messages")
        ):
            return self.reconnect()
        for cid in self.subscribed - self.watched:
            for evt in MESSAGE_EVENTS:
                try:
                    await self.cmd("UNSUBSCRIBE", {"channel_id": cid}, evt=evt)
                except Exception:
                    pass
        channels = {
            k: v for k, v in self.state["channels"].items() if k in self.watched
        }
        for cid in self.watched - self.subscribed:
            try:
                chan = await self.cmd("GET_CHANNEL", {"channel_id": cid})
                channels[cid] = {
                    "name": chan.get("name"),
                    "messages": [
                        self._message(m) for m in (chan.get("messages") or [])
                    ][-KEEP:],
                }
                for evt in MESSAGE_EVENTS:
                    await self.cmd("SUBSCRIBE", {"channel_id": cid}, evt=evt)
            except Exception as e:
                channels[cid] = {"name": None, "messages": [], "error": str(e)}
        self.subscribed = set(self.watched)
        self._set(channels=channels)

    async def guilds(self):
        return (await self.cmd("GET_GUILDS")).get("guilds", [])

    async def channels(self, guild_id):
        return (await self.cmd("GET_CHANNELS", {"guild_id": guild_id})).get(
            "channels", []
        )

    async def lobby(self, guild_id):
        voice = [c for c in await self.channels(guild_id) if c.get("type") == 2]
        found = await asyncio.gather(
            *(self.cmd("GET_CHANNEL", {"channel_id": c["id"]}) for c in voice)
        )
        return [
            {
                "id": c["id"],
                "name": c.get("name"),
                "members": [
                    self._member(v) for v in (f or {}).get("voice_states") or []
                ],
            }
            for c, f in zip(voice, found)
        ]

    def _event(self, evt, data):
        members = self.state["members"]
        if evt == "VOICE_SETTINGS_UPDATE":
            self._voice(data)
        elif evt == "VOICE_CHANNEL_SELECT":
            asyncio.create_task(self._channel())
        elif evt in ("VOICE_STATE_CREATE", "VOICE_STATE_UPDATE"):
            m = self._member(data)
            old = next((x for x in members if x["id"] == m["id"]), None)
            m["speaking"] = bool(old and old["speaking"])
            self._set(
                members=[m if x["id"] == m["id"] else x for x in members]
                if old
                else members + [m]
            )
        elif evt == "VOICE_STATE_DELETE":
            self._set(members=[x for x in members if x["id"] != data["user"]["id"]])
        elif evt in ("SPEAKING_START", "SPEAKING_STOP"):
            talking = evt == "SPEAKING_START"
            self._set(
                members=[
                    {**m, "speaking": talking} if m["id"] == data.get("user_id") else m
                    for m in members
                ]
            )
        elif evt == "NOTIFICATION_CREATE":
            self.on_notification(
                "Discord", data.get("title") or "Discord", data.get("body") or ""
            )
        elif evt in MESSAGE_EVENTS:
            chan = self.state["channels"].get(data.get("channel_id"))
            msg = data.get("message") or {}
            if not chan or not msg.get("id"):
                return
            rest = [m for m in chan["messages"] if m["id"] != msg["id"]]
            if evt == "MESSAGE_DELETE":
                chan["messages"] = rest
            elif evt == "MESSAGE_CREATE":
                chan["messages"] = (rest + [self._message(msg)])[-KEEP:]
            else:
                chan["messages"] = [
                    self._message(msg) if m["id"] == msg["id"] else m
                    for m in chan["messages"]
                ]
            self.on_change()

    async def set_mute(self, value=None):
        await self.cmd(
            "SET_VOICE_SETTINGS",
            {"mute": (not self.state["mute"]) if value is None else bool(value)},
        )

    async def set_deaf(self, value=None):
        await self.cmd(
            "SET_VOICE_SETTINGS",
            {"deaf": (not self.state["deaf"]) if value is None else bool(value)},
        )

    async def set_ptt(self, value=None):
        on = (not self.state["ptt"]) if value is None else bool(value)
        await self.cmd(
            "SET_VOICE_SETTINGS",
            {"mode": {"type": "PUSH_TO_TALK" if on else "VOICE_ACTIVITY"}},
        )

    async def set_volume(self, side, percent):
        await self.cmd(
            "SET_VOICE_SETTINGS", {side: {"volume": max(0, min(100, round(percent)))}}
        )

    async def leave(self):
        await self.cmd("SELECT_VOICE_CHANNEL", {"channel_id": None})

    async def join(self, channel_id):
        await self.cmd(
            "SELECT_VOICE_CHANNEL", {"channel_id": channel_id, "force": True}
        )

    async def set_user(self, user_id, volume=None, mute=None):
        args = {"user_id": user_id}
        if volume is not None:
            args["volume"] = max(0, min(200, round(volume)))
        if mute is not None:
            args["mute"] = bool(mute)
        data = await self.cmd("SET_USER_VOICE_SETTINGS", args)
        for m in self.state["members"]:
            if m["id"] == user_id:
                m["volume"] = round(data.get("volume", m["volume"]))
                m["local_mute"] = bool(data.get("mute", m["local_mute"]))
        self.on_change()
