from . import deck, i18n
from .focus import app_name

DISCORD = (
    "discord.exe",
    "discord",
    "discordptb.exe",
    "discordcanary.exe",
    "discord ptb",
    "discord canary",
    "com.discordapp.discord",
)
OBS = (
    "obs64.exe",
    "obs32.exe",
    "obs.exe",
    "obs",
    "OBS.app",
    "obs studio",
    "com.obsproject.Studio",
)
STREAMLABS = (
    "streamlabs obs.exe",
    "streamlabs desktop.exe",
    "streamlabs.exe",
    "streamlabs-desktop",
)

PROFILES = {
    "general": (
        "core.starter_general",
        "gamepad",
        ("steam.exe", "steam", "Steam.app", *DISCORD),
    ),
    "dev": (
        "core.starter_dev",
        "terminal",
        (
            "code.exe",
            "code",
            "Visual Studio Code.app",
            "com.microsoft.VSCode",
            "code - insiders.exe",
            "code-insiders",
            "Visual Studio Code - Insiders.app",
            "codium.exe",
            "vscodium",
            "cursor.exe",
            "Cursor.app",
            "windsurf.exe",
            "Windsurf.app",
            "idea64.exe",
            "idea",
            "IntelliJ IDEA.app",
            "pycharm64.exe",
            "pycharm",
            "PyCharm.app",
        ),
    ),
    "stream": ("core.starter_stream", "broadcast", (*OBS, *STREAMLABS)),
    "record": ("core.starter_record", "record", ()),
}

APPS = {
    "discord": DISCORD,
    "agents": ("claude", "codex", "opencode"),
    "obs": OBS,
    "streamlabs": STREAMLABS,
    "twitch": (),
    "youtube": (),
    "spotify": ("spotify",),
    "sonar": (),
    "homeassistant": (),
    "elgato": (),
    "hue": (),
    "weather": (),
}

NEEDS_CONFIG = {
    "discord": ("client_id", "client_secret"),
    "weather": ("city",),
    "streamlabs": ("token",),
    "twitch": ("client_id",),
    "youtube": ("client_id", "client_secret"),
    "spotify": ("client_id",),
    "homeassistant": ("token",),
}


def available(host):
    return {
        p.id
        for p in host.plugins.values()
        if host.enabled(p) and all(p.config.get(k) for k in NEEDS_CONFIG.get(p.id, ()))
    }


def restore(current, defaults):
    return {
        **current,
        "pages": defaults["pages"],
        "profiles": defaults["profiles"],
        "defaultProfile": defaults.get("defaultProfile"),
    }


def build(enabled, state, landing="general", apps=()):
    pages = []
    profiles = []
    installed = {}
    for app in apps:
        installed.setdefault(app_name(app.get("process")), app)

    def add_page(name, icon, widgets, requires=None):
        page = deck.page(name, icon, widgets)
        if requires:
            page["requires"] = requires
        pages.append(page)
        return page["id"]

    def profile(key, page_ids):
        name, icon, programs = PROFILES[key]
        profiles.append(
            {
                "id": deck.new_id(),
                "name": i18n.t(name),
                "icon": icon,
                "pages": page_ids,
                "apps": list(programs),
            }
        )

    def w(kind, x, y, width, height, **props):
        if "label" in props:
            props["label"] = i18n.t(props["label"])
        if "." in kind:
            props.setdefault("requires", kind.split(".")[0])
        return {
            "id": deck.new_id(),
            "type": kind,
            "x": x,
            "y": y,
            "w": width,
            "h": height,
            **props,
        }

    def key(
        x,
        y,
        width,
        height,
        label,
        icon,
        action,
        *,
        active=None,
        icon_on=None,
        label_on=None,
        **args,
    ):
        props = {
            "label": label,
            "icon": icon,
            "iconSize": "l",
            "requires": action.split(".")[0],
            "actions": [{"do": action, **args}],
        }
        if active:
            props["rules"] = [
                {
                    "name": i18n.t(label),
                    "conds": [{"path": active, "op": "true"}],
                    "active": True,
                    **({"icon": icon_on} if icon_on else {}),
                    **({"label": i18n.t(label_on)} if label_on else {}),
                }
            ]
        return w("button", x, y, width, height, **props)

    def volume(
        x,
        y,
        width,
        height,
        control="windows.volume",
        label="core.pc_sound",
        icon="volume",
        **props,
    ):
        return w(
            "slider",
            x,
            y,
            width,
            height,
            control=control,
            label=label,
            icon=icon,
            requires=control.split(".")[0],
            **props,
        )

    def clock(x, y, width, height):
        return w("clock", x, y, width, height)

    def rings(x, y, width, height, *metrics, design="card"):
        return w("rings", x, y, width, height, metrics=list(metrics), design=design)

    def capture(x, y, width, height):
        return key(
            x, y, width, height, "core.screenshot", "camera", "windows.screenshot"
        )

    def launch(x, y, width, height, processes, fallback, icon="app"):
        app = next(
            (
                installed[name]
                for process in processes
                if (name := app_name(process)) in installed
            ),
            None,
        )
        if not app:
            return fallback
        label = (
            "VSCode"
            if app_name(app["process"])
            in ("code", "visual studio code", "com.microsoft.vscode")
            else app["name"]
        )
        return key(
            x,
            y,
            width,
            height,
            label,
            icon,
            "windows.app",
            path=app["path"],
            process=app["process"],
            mode="open",
        )

    pc = (
        "windows" in enabled
    )  # Linux exposes the portable PC actions under the same ID.
    media = "media" in enabled
    has_discord = "discord" in enabled
    shortcut_width = 2 if has_discord else 5
    common = [
        clock(0, 0, 6, 4 if "weather" in enabled else 6),
        w("weather.now", 0, 4, 6, 2) if "weather" in enabled else None,
        w("media.player", 6, 0, 10, 4, design="ambient")
        if media
        else rings(6, 0, 10, 6, "cpu", "ram", "gpu", "disk"),
        w("battery.list", 0, 6, 5, 4)
        if (state.get("battery") or {}).get("devices") and "battery" in enabled
        else rings(0, 6, 5, 4, "cpu", "gpu", design="ring"),
        volume(5, 6, 2, 4, design="rail", direction="v")
        if pc
        else rings(5, 6, 2, 4, "ram", "disk"),
        key(
            7,
            6,
            4,
            2,
            "core.mic",
            "mic",
            "discord.mute",
            active="discord.mute",
            icon_on="mic-off",
        )
        if has_discord
        else key(
            7,
            6,
            4,
            2,
            "core.mic",
            "mic",
            "windows.mic_mute",
            active="windows.mic_muted",
            icon_on="mic-off",
        )
        if pc
        else None,
        key(
            7,
            8,
            4,
            2,
            "core.headset",
            "headphones",
            "discord.deafen",
            active="discord.deaf",
            icon_on="headphones-off",
        )
        if has_discord
        else key(
            7,
            8,
            4,
            2,
            "core.pc_sound",
            "volume",
            "windows.mute",
            active="windows.muted",
            icon_on="volume-off",
        )
        if pc
        else None,
        launch(
            11,
            6,
            shortcut_width,
            2,
            ("steam",),
            key(
                11,
                6,
                shortcut_width,
                2,
                "core.file_explorer",
                "folder",
                "windows.explorer",
            ),
            "steam",
        )
        if pc
        else None,
        capture(11, 8, shortcut_width, 2) if pc else None,
    ]
    if not pc:
        common[-2:] = [
            w(
                "timer",
                11 if has_discord else 7,
                6,
                2 if has_discord else 9,
                4,
                label="core.focus",
                minutes=25,
                mode="down",
            )
        ]
    if media:
        common.append(w("media.lyrics", 6, 4, 10, 2, style="fill"))
    if has_discord:
        common.append(w("discord.voice", 13, 6, 3, 4, compact=False))
    general = [add_page("core.starter_general", "home", common)]
    if has_discord:
        general.append(
            add_page(
                "core.starter_voice",
                "discord",
                [
                    w("discord.voice", 0, 0, 11, 6),
                    w("media.player", 11, 0, 5, 6, design="cover")
                    if media
                    else clock(11, 0, 5, 6),
                    key(
                        0,
                        6,
                        4,
                        4,
                        "core.mic",
                        "mic",
                        "discord.mute",
                        active="discord.mute",
                        icon_on="mic-off",
                    ),
                    key(
                        4,
                        6,
                        4,
                        4,
                        "core.headset",
                        "headphones",
                        "discord.deafen",
                        active="discord.deaf",
                        icon_on="headphones-off",
                    ),
                    volume(
                        8,
                        6,
                        8,
                        2,
                        "discord.output",
                        "core.discord",
                        "headphones",
                        design="rail",
                    ),
                    volume(
                        8, 8, 8, 2, "discord.input", "core.mic", "mic", design="rail"
                    ),
                ],
                "discord",
            )
        )
    if media or "spotify" in enabled:
        spotify = "spotify" in enabled
        general.append(
            add_page(
                "Spotify" if spotify else "core.music",
                "music",
                [
                    w(
                        "spotify.player" if spotify else "media.player",
                        0,
                        0,
                        7,
                        10,
                        design="cover",
                    ),
                    w("media.lyrics", 7, 0, 9, 8, requires="media")
                    if media
                    else clock(7, 0, 9, 8),
                    volume(7, 8, 9, 2, "spotify.volume", label="Spotify", design="rail")
                    if spotify
                    else volume(7, 8, 9, 2, design="rail")
                    if pc
                    else clock(7, 8, 9, 2),
                ],
                "spotify" if spotify else "media",
            )
        )
    sonar = (state.get("sonar") or {}).get("monitoring") or {}
    channels = [
        (channel, label, icon)
        for channel, label, icon in (
            ("master", "core.master", "volume"),
            ("game", "core.game", "gamepad"),
            ("chatRender", "core.chat", "chat"),
            ("chatCapture", "core.mic", "mic"),
            ("media", "core.media", "music"),
        )
        if channel in sonar and not sonar[channel].get("missing")
    ]
    if "sonar" in enabled and channels:
        rail = 12 // len(channels)
        edge = rail * len(channels)
        general.append(
            add_page(
                "core.mixer",
                "sliders",
                [
                    *(
                        volume(
                            i * rail,
                            0,
                            rail,
                            10,
                            "sonar.volume",
                            label,
                            icon,
                            design="glass",
                            direction="v",
                            channel=channel,
                        )
                        for i, (channel, label, icon) in enumerate(channels)
                    ),
                    w("media.player", edge, 0, 16 - edge, 5, design="minimal")
                    if media
                    else clock(edge, 0, 16 - edge, 5),
                    key(
                        edge,
                        5,
                        16 - edge,
                        3,
                        "core.mic",
                        "mic",
                        "sonar.mute",
                        active="sonar.monitoring.chatCapture.muted",
                        icon_on="mic-off",
                        channel="chatCapture",
                        mix="both",
                        op="toggle",
                    )
                    if "chatCapture" in {c[0] for c in channels}
                    else rings(edge, 5, 16 - edge, 3, "cpu", "ram", design="ring"),
                    clock(edge, 8, 16 - edge, 2),
                ],
                "sonar",
            )
        )
    profile("general", general)

    dev = [
        w("agents.sessions", 0, 0, 10, 6)
        if "agents" in enabled
        else rings(0, 0, 10, 6, "cpu", "ram", "disk"),
        w("agents.usage", 10, 0, 6, 4)
        if "agents" in enabled
        else w(
            "graph", 10, 0, 6, 4, label="core.cpu", path="system.cpu", max=100, unit="%"
        ),
        w("timer", 10, 4, 6, 2, label="core.focus", minutes=25, mode="down"),
        w("notifications.list", 10, 6, 6, 4)
        if "notifications" in enabled
        else clock(10, 6, 6, 4),
        w("media.player", 0, 8, 10, 2, design="bar", seek=False)
        if media
        else clock(0, 8, 10, 2),
    ]
    if pc:
        dev.extend(
            [
                launch(
                    0,
                    6,
                    4,
                    2,
                    PROFILES["dev"][2],
                    key(0, 6, 4, 2, "core.file_explorer", "folder", "windows.explorer"),
                ),
                key(4, 6, 3, 2, "core.task_manager_2", "cpu", "windows.task_manager"),
                key(
                    7,
                    6,
                    3,
                    2,
                    "core.pc_sound",
                    "volume",
                    "windows.mute",
                    active="windows.muted",
                    icon_on="volume-off",
                ),
            ]
        )
    else:
        dev.append(rings(0, 6, 10, 2, "cpu", "ram", "disk", design="ring"))
    dev_page = add_page("core.starter_dev", "terminal", dev)
    general.append(dev_page)
    profile("dev", [dev_page])

    def standby(record):
        wide = 10 if record else 8
        return [
            w(
                "timer",
                0,
                0,
                wide,
                7,
                label="core.starter_elapsed" if record else "core.starter_countdown",
                mode="up" if record else "down",
                minutes=5,
            ),
            rings(wide, 0, 16 - wide, 4, "cpu", "disk" if record else "gpu"),
            volume(
                wide, 4, 16 - wide, 3, design="rail" if record else "seg", direction="h"
            )
            if pc
            else clock(wide, 4, 16 - wide, 3),
            w("media.player", 0, 7, 8, 3, design="bar", seek=False)
            if media
            else clock(0, 7, 8, 3),
            capture(8, 7, 4, 3) if pc else None,
            key(12, 7, 4, 3, "core.file_explorer", "folder", "windows.explorer")
            if pc and record
            else key(12, 7, 4, 3, "core.task_manager_2", "cpu", "windows.task_manager")
            if pc
            else rings(8, 7, 8, 3, "ram", design="ring"),
        ]

    for mode in ("stream", "record"):
        record = mode == "record"
        name, icon, _ = PROFILES[mode]
        start = len(pages)
        connected, disconnected = [], []
        for studio in ("obs", "streamlabs"):
            if studio not in enabled:
                continue
            obs_recording = record and studio == "obs"
            instrument = [
                w(f"{studio}.monitor", 0, 0, 10, 6, view="program", every="2")
                if record and studio == "obs"
                else w(f"{studio}.scenes", 0, 0, 10, 6),
                w(f"{studio}.status", 10, 0, 6, 4),
                key(
                    10,
                    4,
                    6,
                    2,
                    "core.starter_start_record"
                    if record
                    else "core.starter_start_live",
                    icon,
                    f"{studio}.{mode}",
                    active=f"{studio}.{'recording' if record else 'streaming'}",
                    icon_on="stop",
                    label_on="core.starter_stop_record"
                    if record
                    else "core.starter_stop_live",
                ),
                key(
                    0,
                    6,
                    4,
                    4,
                    "core.mic",
                    "mic",
                    f"{studio}.mic",
                    active=f"{studio}.mic_muted",
                    icon_on="mic-off",
                ),
                key(
                    4,
                    6,
                    6,
                    2,
                    "core.starter_pause"
                    if obs_recording
                    else "core.starter_replay_buffer",
                    "pause" if obs_recording else "repeat",
                    f"{studio}.pause" if obs_recording else f"{studio}.replay",
                    active="obs.paused" if obs_recording else f"{studio}.replay",
                ),
                key(
                    4,
                    8,
                    6,
                    2,
                    "core.screenshot" if obs_recording else "core.starter_save_replay",
                    "camera" if obs_recording else "bookmark",
                    f"{studio}.screenshot"
                    if obs_recording
                    else f"{studio}.save_replay",
                ),
                w(f"{studio}.mixer", 10, 6, 6, 4),
            ]
            pid = add_page(
                "OBS" if studio == "obs" else "Streamlabs",
                "monitor" if obs_recording else "video" if studio == "obs" else "film",
                instrument,
                studio,
            )
            (
                connected
                if (state.get(studio) or {}).get("connected")
                else disconnected
            ).append(pid)
        tools = add_page(
            "core.starter_tools" if connected else name, "timer", standby(record)
        )
        screens = [*connected, tools, *disconnected]
        order = {pid: i for i, pid in enumerate(screens)}
        pages[start:] = sorted(pages[start:], key=lambda p: order[p["id"]])
        if not record and "twitch" in enabled:
            screens.append(
                add_page(
                    "Twitch",
                    "chat",
                    [
                        w("twitch.chat", 0, 0, 10, 10),
                        w("twitch.events", 10, 0, 6, 6),
                        w(
                            "value",
                            10,
                            6,
                            6,
                            2,
                            label="core.starter_viewers",
                            icon="eye",
                            text="{twitch.viewers}",
                        ),
                        key(
                            10, 8, 3, 2, "core.starter_clip", "scissors", "twitch.clip"
                        ),
                        key(
                            13,
                            8,
                            3,
                            2,
                            "core.starter_marker",
                            "bookmark",
                            "twitch.marker",
                        ),
                    ],
                    "twitch",
                )
            )
        if not record and "youtube" in enabled:
            screens.append(
                add_page(
                    "YouTube",
                    "video",
                    [
                        w(
                            "value",
                            0,
                            0,
                            10,
                            6,
                            label="YouTube",
                            icon="video",
                            text="{youtube.title}",
                        ),
                        w(
                            "value",
                            10,
                            0,
                            6,
                            6,
                            label="core.starter_viewers",
                            icon="eye",
                            text="{youtube.viewers}",
                        ),
                        w(
                            "value",
                            0,
                            6,
                            8,
                            4,
                            label="core.starter_subscribers",
                            icon="user",
                            text="{youtube.subscribers}",
                        ),
                        clock(8, 6, 8, 4),
                    ],
                    "youtube",
                )
            )
        if not record:
            for lights in ("hue", "elgato"):
                data = state.get(lights) or {}
                targets = [
                    (key, label)
                    for key, label in (data.get("names") or {}).items()
                    if (data.get("brightness") or {}).get(key) is not None
                ][:4]
                if lights not in enabled or not targets:
                    continue
                width = 16 // len(targets)
                screens.append(
                    add_page(
                        "Philips Hue" if lights == "hue" else "Elgato",
                        "lightbulb",
                        [
                            volume(
                                i * width,
                                0,
                                width,
                                10,
                                f"{lights}.brightness",
                                label,
                                "lightbulb",
                                design="glass",
                                direction="v",
                                light=key,
                            )
                            for i, (key, label) in enumerate(targets)
                        ],
                        lights,
                    )
                )
        profile(mode, screens)

    if "homeassistant" in enabled:
        general.append(
            add_page(
                "Home Assistant",
                "home",
                [
                    w("homeassistant.activity", 0, 0, 10, 10),
                    w(
                        "value",
                        10,
                        0,
                        6,
                        4,
                        label="core.starter_lights_on",
                        icon="lightbulb",
                        text="{homeassistant.lights_on}",
                    ),
                    clock(10, 4, 6, 6),
                ],
                "homeassistant",
            )
        )

    default_profile = profiles[list(PROFILES).index(landing)]["id"]
    return {
        **deck.empty(),
        "pages": pages,
        "profiles": profiles,
        "defaultProfile": default_profile,
    }
