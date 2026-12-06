import asyncio
import colorsys
import math
import re

import aiohttp
from aiohttp import web
from zeroconf import IPVersion, ServiceStateChange
from zeroconf.asyncio import AsyncServiceBrowser, AsyncServiceInfo, AsyncZeroconf

from dashhub.api import Plugin, action, button, control, field, slider

PORT = 9123
SERVICE = "_elg._tcp.local."
MDNS = True
TIMEOUT = aiohttp.ClientTimeout(total=3)
BAD = (aiohttp.ClientError, OSError, ValueError, LookupError, TypeError, AttributeError)
MODES = [
    ["toggle", "elgato.toggle"],
    ["on", "elgato.turn_on"],
    ["off", "elgato.turn_off"],
]
LIGHT = field("light", "elgato.light", kind="remote", url="/p/elgato/lights")


def rgb(color):
    color = str(color or "").strip().lower()
    if m := re.fullmatch(r"#([0-9a-f]{3}|[0-9a-f]{6})", color):
        digits = m[1] if len(m[1]) == 6 else "".join(c * 2 for c in m[1])
        return [int(digits[i : i + 2], 16) / 255 for i in (0, 2, 4)]
    if m := re.fullmatch(r"oklch\(([\d.]+) ([\d.]+) ([\d.]+)\)", color):
        lightness, chroma, hue = map(float, m.groups())
        a, b = (
            chroma * math.cos(math.radians(hue)),
            chroma * math.sin(math.radians(hue)),
        )
        lc = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3
        mc = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3
        sc = (lightness - 0.0894841775 * a - 1.2914855480 * b) ** 3
        linear = [
            max(0.0, min(1.0, v))
            for v in (
                4.0767416621 * lc - 3.3077115913 * mc + 0.2309699292 * sc,
                -1.2684380046 * lc + 2.6097574011 * mc - 0.3413193965 * sc,
                -0.0041960863 * lc - 0.7034186147 * mc + 1.7076147010 * sc,
            )
        ]
        return [
            12.92 * v if v <= 0.0031308 else 1.055 * v ** (1 / 2.4) - 0.055
            for v in linear
        ]
    return None


class Elgato(Plugin):
    id = "elgato"
    opt_in = True
    name = "elgato.name"
    description = "elgato.description"
    icon = "sun"
    interval = 3
    settings = [
        field(
            "addresses", "elgato.addresses", kind="list", help="elgato.addresses_help"
        )
    ]
    presets = [
        button("elgato.light_action", "sun", "elgato.light", mode="toggle"),
        slider("elgato.brightness", "sun", "elgato.brightness"),
    ]

    async def start(self):
        self.lights = {}
        self.ids = {}
        self.found = {}
        self.missing = []
        self.zc = None
        self.publish(self._state())
        if MDNS:
            try:
                self.zc = AsyncZeroconf()
                self.browser = AsyncServiceBrowser(
                    self.zc.zeroconf, SERVICE, handlers=[self._seen]
                )
            except OSError as e:
                print(f"elgato: mDNS unavailable: {e!r}", flush=True)
                self.zc = None

    async def stop(self):
        if self.zc:
            await self.browser.async_cancel()
            await self.zc.async_close()

    def status(self):
        if self.missing:
            return self.t("elgato.isnt_answering", name=", ".join(self.missing))
        return None if self.lights else self.t("elgato.no_light_found")

    def routes(self):
        return [("GET", "lights", self.lights_route)]

    async def lights_route(self, _):
        return web.json_response(
            sorted(
                (
                    {"value": k, "label": v["name"], "icon": "sun"}
                    for k, v in self.lights.items()
                ),
                key=lambda i: i["label"],
            )
        )

    # Lights

    def _seen(self, zeroconf, service_type, name, state_change):
        if state_change is ServiceStateChange.Removed:
            self.found.pop(name, None)
        else:
            self.found[name] = None

    async def poll(self):
        for name, address in list(self.found.items()):
            if address is None:
                info = AsyncServiceInfo(SERVICE, name)
                if await info.async_request(
                    self.zc.zeroconf, 1000
                ) and info.parsed_addresses(IPVersion.V4Only):
                    self.found[name] = (
                        f"{info.parsed_addresses(IPVersion.V4Only)[0]}:{info.port}"
                    )
        typed = [
            str(a).strip() for a in self.config.get("addresses") or [] if str(a).strip()
        ]
        addresses = list(
            dict.fromkeys(
                [a if ":" in a else f"{a}:{PORT}" for a in typed]
                + [a for a in self.found.values() if a]
            )
        )
        answered = await asyncio.gather(*(self._read(a) for a in addresses))
        self.missing = list(
            dict.fromkeys(
                self.lights[self.ids[a]]["name"] if a in self.ids else a
                for a, ok in zip(addresses, answered)
                if not ok
            )
        )
        for k, light in self.lights.items():
            if k not in answered:
                light["state"] = None
        return self._state()

    async def _read(self, address):
        try:
            async with self.http.get(
                f"http://{address}/elgato/lights", timeout=TIMEOUT
            ) as r:
                state = (await r.json(content_type=None))["lights"][0]
            if address not in self.ids:
                async with self.http.get(
                    f"http://{address}/elgato/accessory-info", timeout=TIMEOUT
                ) as r:
                    info = await r.json(content_type=None)
                key = re.sub(r"[^\w-]", "-", str(info.get("serialNumber") or address))
                product = str(info.get("productName") or "")
                self.lights[key] = {
                    "name": str(info.get("displayName") or product or address),
                    "strip": "strip" in product.lower(),
                }
                self.ids[address] = key
        except BAD:
            return None
        key = self.ids[address]
        self.lights[key].update(address=address, state=state)
        return key

    def _state(self):
        on, level, kelvin, names = {}, {}, {}, {}
        for k, light in self.lights.items():
            s = light.get("state")
            names[k] = light["name"]
            on[k] = bool(s.get("on")) if s else None
            level[k] = s.get("brightness", 0) / 100 if s else None
            kelvin[k] = (
                round(1e6 / s["temperature"]) if s and s.get("temperature") else None
            )
        return {
            "connected": any(light.get("state") for light in self.lights.values()),
            "on": on,
            "brightness": level,
            "temperature": kelvin,
            "names": names,
        }

    def _light(self, light):
        if light not in self.lights:
            raise ValueError(self.t("elgato.pick_a_light"))
        return self.lights[light]

    async def _put(self, light, values):
        target = self._light(light)
        try:
            async with self.http.put(
                f"http://{target['address']}/elgato/lights",
                timeout=TIMEOUT,
                json={"numberOfLights": 1, "lights": [values]},
            ) as r:
                r.raise_for_status()
        except (aiohttp.ClientError, OSError) as e:
            raise ConnectionError(
                self.t("elgato.isnt_answering", name=target["name"])
            ) from e

    # Actions

    @action(
        "light",
        "elgato.light_action",
        icon="sun",
        active="elgato.on.{light}",
        fields=[
            LIGHT,
            field(
                "mode",
                "elgato.what_to_do",
                kind="select",
                default="toggle",
                choices=MODES,
            ),
        ],
    )
    async def light(self, light="", mode="toggle"):
        on = mode == "on" or (
            mode == "toggle" and not (self._light(light).get("state") or {}).get("on")
        )
        await self._put(light, {"on": int(on)})

    @control(
        "brightness",
        "elgato.brightness",
        icon="sun",
        value="elgato.brightness.{light}",
        tap="elgato.light",
        fields=[LIGHT],
    )
    async def brightness(self, value=0, light=""):
        level = max(0.0, min(1.0, float(value or 0)))
        await self._put(
            light,
            {"on": 1, "brightness": max(1, round(level * 100))} if level else {"on": 0},
        )

    @action(
        "temperature",
        "elgato.temperature_action",
        icon="sun",
        fields=[
            LIGHT,
            field(
                "kelvin",
                "elgato.kelvin",
                kind="number",
                default=4500,
                help="elgato.kelvin_help",
            ),
        ],
    )
    async def temperature(self, light="", kelvin=4500):
        await self._put(
            light,
            {
                "on": 1,
                "temperature": max(
                    143, min(344, round(1e6 / max(float(kelvin or 4500), 1)))
                ),
            },
        )

    @action(
        "color",
        "elgato.color_action",
        icon="drop",
        fields=[LIGHT, field("color", "elgato.color", kind="bgcolor", source="on")],
    )
    async def color(self, light="", color=""):
        if not self._light(light)["strip"]:
            raise ValueError(self.t("elgato.only_the_light_strip"))
        values = rgb(color)
        if values is None:
            raise ValueError(self.t("elgato.pick_a_color"))
        hue, saturation, _ = colorsys.rgb_to_hsv(*values)
        await self._put(
            light,
            {"on": 1, "hue": round(hue * 360), "saturation": round(saturation * 100)},
        )
