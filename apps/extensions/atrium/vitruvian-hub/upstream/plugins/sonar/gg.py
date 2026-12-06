import json

import aiohttp

GG_URL = "https://127.0.0.1:6327/subApps"


class Backend:
    offline = "sonar.sonar_isnt_responding_is_steelseries_gg"

    def __init__(self, plugin, channels):
        self.plugin = plugin
        self.channels = channels
        self.base = None

    async def _call(self, method, path):
        http = self.plugin.http
        for attempt in range(2):
            if self.base is None or attempt:
                async with http.get(GG_URL, ssl=False) as r:
                    self.base = (await r.json())["subApps"]["sonar"]["metadata"][
                        "webServerAddress"
                    ]
            try:
                async with http.request(method, self.base + path) as r:
                    r.raise_for_status()
                    return await r.json(content_type=None)
            except aiohttp.ClientError:
                if attempt:
                    raise

    async def read(self):
        streamer = await self._call("GET", "/mode") == "stream"
        data = await self._call(
            "GET", "/volumeSettings/" + ("streamer" if streamer else "classic")
        )

        def pick(node, mix):
            v = node["stream"][mix] if streamer else node["classic"]
            return {"vol": round(v["volume"], 2), "muted": v["muted"]}

        out = {"streamer": streamer}
        for mix in ("monitoring", "streaming") if streamer else ("monitoring",):
            out[mix] = {"master": pick(data["masters"], mix)}
            for channel, _ in self.channels[1:]:
                out[mix][channel] = pick(data["devices"][channel], mix)
        out["both"] = out["monitoring"]
        return out

    async def set(self, channel, mix, key, value, last):
        streamer = last["streamer"]
        names = {
            "volume": "volume" if streamer else "Volume",
            "mute": "isMuted" if streamer else "Mute",
        }
        prefix = (
            f"/volumeSettings/streamer/{mix}" if streamer else "/volumeSettings/classic"
        )
        await self._call("PUT", f"{prefix}/{channel}/{names[key]}/{json.dumps(value)}")
