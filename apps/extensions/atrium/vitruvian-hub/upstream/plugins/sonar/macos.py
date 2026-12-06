import asyncio

from . import headset


class Backend:
    offline = "sonar.no_steelseries_headset_found"

    def __init__(self, plugin, channels):
        self.plugin = plugin
        self.channels = channels
        self.direct = headset.Direct()

    def close(self):
        self.direct.close()

    async def read(self):
        info = await asyncio.to_thread(self.direct.read)
        if not info:
            raise RuntimeError(self.plugin.t(self.offline))
        monitoring = {
            channel: {"vol": 1.0, "muted": False, "missing": channel != "master"}
            for channel, _ in self.channels
        }
        return {
            "streamer": False,
            "monitoring": monitoring,
            "both": monitoring,
            "via": "direct",
            "headset": info,
        }

    async def set(self, _channel, _mix, _key, _value, _last):
        raise RuntimeError(self.plugin.t("sonar.this_channel_isnt_available"))

    async def settings(self):
        return []

    async def change(self, _setting, _value):
        raise RuntimeError(self.plugin.t(self.offline))
