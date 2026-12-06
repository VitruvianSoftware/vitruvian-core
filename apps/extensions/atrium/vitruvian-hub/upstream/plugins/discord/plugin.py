import asyncio
import copy
import os
import sys
import time

from aiohttp import web

from dashhub import xdg
from dashhub.api import Plugin, action, control, field, slider

from .rpc import Discord as Rpc

LOCAL = {"127.0.0.1", "::1"}
STATUS = {
    "no_app": "discord.enter_the_id_and_secret_of",
    "connecting": "discord.connecting_to_discord",
    "need_auth": "discord.discord_is_waiting_for_your_approval",
    "closed": "discord.discord_is_closed_trying_again_in",
}
LOBBY_EVERY = 15
HELP = "discord.create_an_application_at_discord_com"
GUILD = field("guild", "discord.server", kind="remote", url="/p/discord/guilds")
VOICE = field(
    "channel",
    "discord.voice_channel",
    kind="remote",
    url="/p/discord/channels?kind=voice&guild={guild}",
)
TEXTS = field(
    "channels",
    "discord.followed_channels",
    kind="remote",
    multi=True,
    url="/p/discord/channels?kind=text&guild={guild}",
    help="discord.pick_a_server_above_then_add",
)
ROTATE = field(
    "rotate",
    "discord.cycle_through_channels_automatically",
    kind="bool",
    default=False,
    help="discord.otherwise_tap_a_channel_in_the",
)
EVERY = field(
    "every",
    "discord.seconds_on_each_channel",
    kind="number",
    default=10,
    help="discord.for_automatic_cycling_it_pauses_for",
)


class Discord(Plugin):
    id = "discord"
    name = "discord.discord"
    icon = "discord"
    description = "discord.mic_deafen_voice_channel_per_person"
    interval = 5
    settings = [
        field("client_id", "discord.application_id_client_id", help=HELP),
        field(
            "client_secret", "discord.application_secret_client_secret", kind="secret"
        ),
        field(
            "hide_self",
            "discord.hide_me_from_the_voice_channel_list",
            kind="bool",
            default=False,
            quick=True,
        ),
    ]
    presets = [
        slider("discord.discord_mic", "mic", "discord.input"),
        slider("discord.discord_output", "headphones", "discord.output"),
    ]
    widgets = [
        dict(
            type="discord.voice",
            may=[
                "discord.mute",
                "discord.deafen",
                "discord.set_volume",
                "discord.user_volume",
                "discord.user_mute",
                "discord.open_call",
            ],
            label="discord.voice_channel",
            icon="discord",
            w=6,
            h=6,
            fields=[
                field(
                    "design",
                    "discord.layout",
                    kind="variant",
                    default="list",
                    choices=[
                        ["list", "discord.voice_list"],
                        ["grid", "discord.voice_grid"],
                        ["spotlight", "discord.voice_spotlight"],
                        ["faces", "discord.voice_faces"],
                    ],
                ),
            ],
        ),
        dict(
            type="discord.channel",
            may=[],
            label="discord.channel_messages",
            icon="chat",
            w=6,
            h=6,
            fields=[
                GUILD,
                TEXTS,
                ROTATE,
                EVERY,
                field(
                    "design",
                    "discord.layout",
                    kind="variant",
                    default="list",
                    choices=[
                        ["list", "discord.chat_list"],
                        ["cozy", "discord.chat_cozy"],
                        ["compact", "discord.chat_compact"],
                        ["latest", "discord.chat_latest"],
                    ],
                ),
                field(
                    "media",
                    "discord.show_images_videos_and_link_previews",
                    kind="bool",
                    default=True,
                ),
            ],
        ),
        dict(
            type="discord.controls",
            may=["discord.mute", "discord.deafen", "discord.leave"],
            label="discord.voice_controls",
            icon="mic",
            w=6,
            h=3,
            fields=[],
        ),
        dict(
            type="discord.lobby",
            may=["discord.join"],
            label="discord.server_voice_channels",
            icon="group",
            w=6,
            h=6,
            fields=[
                GUILD,
                field(
                    "hide_empty",
                    "discord.hide_empty_channels",
                    kind="bool",
                    default=False,
                ),
            ],
        ),
    ]

    async def start(self):
        self.rpc = Rpc(
            self.data_dir / "discord.token.json",
            self.http,
            on_change=self._changed,
            on_notification=lambda app, title, body: self.notify(title, body, app),
        )
        self.rpc.configure(
            self.config.get("client_id"), self.config.get("client_secret")
        )
        self.lobbies, self.lobby_at = set(), 0
        self._changed()
        self.task = asyncio.create_task(self.rpc.run())

    async def stop(self):
        self.task.cancel()
        if self.rpc.transport:
            self.rpc.transport.close()

    async def configure(self):
        self.rpc.configure(
            self.config.get("client_id"), self.config.get("client_secret")
        )
        self._changed()

    def _changed(self):
        state = copy.deepcopy(self.rpc.state)
        state["input_ratio"], state["output_ratio"] = (
            state["input"] / 100,
            state["output"] / 100,
        )
        me = state.get("user_id")
        state["channel_id"] = self.rpc.channel_id
        if state["channel"] == "":
            state["channel"] = ", ".join(
                m["name"] for m in state["members"] if m["id"] != me
            ) or self.t("discord.call")
        state["members"] = [
            {**m, "mute": state["mute"], "deaf": state["deaf"]} if m["id"] == me else m
            for m in state["members"]
            if m["id"] != me or not self.config.get("hide_self")
        ]
        self.publish(state.pop("channels"), part="chat")
        self.publish(state)

    async def poll(self):
        wanted, lobbies = set(), set()
        for page in self.host.deck["pages"]:
            for w in page["widgets"]:
                if w["type"] == "discord.channel":
                    wanted.update(c["value"] for c in w.get("channels") or [])
                    if w.get("channel"):
                        wanted.add(w["channel"])
                elif w["type"] == "discord.lobby" and w.get("guild"):
                    lobbies.add(w["guild"])
        if wanted != self.rpc.watched:
            await self.rpc.watch(wanted)
        if (
            lobbies
            and self.rpc.state["status"] == "ready"
            and (
                lobbies != self.lobbies
                or time.monotonic() - self.lobby_at > LOBBY_EVERY
            )
        ):
            self.lobbies, self.lobby_at = lobbies, time.monotonic()
            rooms = dict(self.host.state.get("discord_lobby") or {})
            for guild in lobbies:
                try:
                    rooms[guild] = await self.rpc.lobby(guild)
                except Exception as e:
                    print(
                        "discord: voice channels of",
                        guild,
                        "unreadable:",
                        repr(e),
                        flush=True,
                    )
            self.publish({g: rooms[g] for g in lobbies if g in rooms}, part="lobby")

    def status(self):
        state = self.rpc.state
        if state["status"] == "error":
            return self.t("discord.error_error", error=state.get("error"))
        if state["status"] == "ready":
            tail = (
                ""
                if state.get("messages") or not self.rpc.watched
                else " " + self.t("discord.discord_refused_access_to_messages")
            )
            return self.t("discord.connected_as_user", user=state.get("user")) + tail
        return self.t(STATUS.get(state["status"]))

    def routes(self):
        return [
            ("GET", "guilds", self.list_guilds),
            ("GET", "channels", self.list_channels),
        ]

    async def list_guilds(self, req):
        if req.remote not in LOCAL:
            raise web.HTTPForbidden()
        try:
            guilds = await self.rpc.guilds()
        except Exception as e:
            raise web.HTTPServiceUnavailable(
                text=self.t("discord.discord_is_not_responding_error", error=e)
            )
        return web.json_response(
            [
                {"value": g["id"], "label": g["name"]}
                for g in sorted(guilds, key=lambda g: g["name"].lower())
            ]
        )

    async def list_channels(self, req):
        if req.remote not in LOCAL:
            raise web.HTTPForbidden()
        guild = req.query.get("guild")
        kind = 2 if req.query.get("kind") == "voice" else 0
        if not guild:
            return web.json_response([])
        try:
            channels = await self.rpc.channels(guild)
            name = (
                next(
                    (g["name"] for g in await self.rpc.guilds() if g["id"] == guild), ""
                )
                if kind == 0
                else ""
            )
        except Exception as e:
            raise web.HTTPServiceUnavailable(
                text=self.t("discord.discord_is_not_responding_error", error=e)
            )
        return web.json_response(
            [
                {
                    "value": c["id"],
                    "label": c["name"],
                    **({"group": name} if name else {}),
                }
                for c in channels
                if c.get("type") == kind
            ]
        )

    @action(
        "mute",
        "discord.mute_or_unmute_the_mic",
        icon="mic",
        icon_on="mic-off",
        short="discord.mute_text",
        active="discord.mute",
    )
    async def mute(self):
        await self.rpc.set_mute()

    @action(
        "deafen",
        "discord.deafen_or_undeafen",
        icon="headphones",
        icon_on="headphones-off",
        short="discord.deafen_text",
        active="discord.deaf",
    )
    async def deafen(self):
        await self.rpc.set_deaf()

    @action(
        "ptt",
        "discord.toggle_push_to_talk",
        icon="keyboard",
        short="discord.push_to_talk",
        active="discord.ptt",
    )
    async def ptt(self):
        await self.rpc.set_ptt()

    @action(
        "leave",
        "discord.leave_the_voice_channel",
        icon="phone-off",
        short="discord.leave_voice",
    )
    async def leave(self):
        await self.rpc.leave()

    @action(
        "open_call",
        "discord.open_the_call_in_discord",
        icon="discord",
        short="discord.open_the_call",
    )
    async def open_call(self):
        if not self.rpc.channel_id:
            raise ValueError(self.t("discord.not_in_a_voice_channel"))
        url = f"discord://-/channels/{self.rpc.guild_id or '@me'}/{self.rpc.channel_id}"
        if sys.platform == "win32":
            os.startfile(url)
        else:
            xdg.spawn(["open" if sys.platform == "darwin" else "xdg-open", url])

    @action(
        "join",
        "discord.join_a_voice_channel",
        icon="volume",
        short="discord.join_a_channel",
        fields=[GUILD, VOICE],
    )
    async def join(self, guild="", channel=""):
        if not channel:
            raise ValueError(self.t("discord.pick_a_voice_channel_in_the"))
        await self.rpc.join(channel)

    @action(
        "set_volume",
        "discord.set_my_volume",
        hidden=True,
        fields=[
            field("side", "discord.input_or_output"),
            field("value", "discord.volume", kind="number"),
        ],
    )
    async def set_volume(self, side="input", value=100):
        await self.rpc.set_volume(
            "output" if side == "output" else "input", float(value)
        )

    @action(
        "user_volume",
        "discord.set_someones_volume",
        hidden=True,
        fields=[
            field("user", "discord.person"),
            field("volume", "discord.volume", kind="number"),
        ],
    )
    async def user_volume(self, user="", volume=100):
        await self.rpc.set_user(user, volume=float(volume))

    @action(
        "user_mute",
        "discord.mute_someone_for_me",
        hidden=True,
        fields=[
            field("user", "discord.person"),
            field("mute", "discord.mute_text_2", kind="bool"),
        ],
    )
    async def user_mute(self, user="", mute=True):
        await self.rpc.set_user(user, mute=bool(mute))

    @control(
        "input",
        "discord.discord_mic_volume",
        icon="mic",
        value="discord.input_ratio",
        muted="discord.mute",
        tap="discord.mute",
    )
    async def input(self, value):
        await self.rpc.set_volume("input", value * 100)

    @control(
        "output",
        "discord.discord_output_volume",
        icon="headphones",
        value="discord.output_ratio",
        muted="discord.deaf",
        tap="discord.deafen",
    )
    async def output(self, value):
        await self.rpc.set_volume("output", value * 100)
