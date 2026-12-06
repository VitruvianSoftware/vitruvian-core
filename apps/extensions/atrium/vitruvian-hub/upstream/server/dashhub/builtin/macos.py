import asyncio
import os
import plistlib
import shlex
import subprocess
import tempfile
from pathlib import Path

import psutil

from .. import i18n
from ..api import Plugin, action, button, control, field, slider
from .apps import AppWatch

SETTINGS_PAGES = [
    ["", "core.home"],
    ["sound", "core.sound"],
    ["display", "core.display"],
    ["bluetooth", "core.bluetooth_devices"],
    ["network", "core.network"],
    ["windowsupdate", "core.system_updates"],
    ["notifications", "core.notifications"],
]
APPLE_SETTINGS_PANES = {
    "": "x-apple.systempreferences:",
    "sound": "x-apple.systempreferences:com.apple.Sound-Settings.extension",
    "display": "x-apple.systempreferences:com.apple.Displays-Settings.extension",
    "bluetooth": "x-apple.systempreferences:com.apple.BluetoothSettings",
    "network": "x-apple.systempreferences:com.apple.Network-Settings.extension",
    "windowsupdate": "x-apple.systempreferences:com.apple.preferences.softwareupdate",
    "notifications": "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
}
APP_DIRS = (
    Path("/Applications"),
    Path("/System/Applications"),
    Path("/System/Applications/Utilities"),
    Path.home() / "Applications",
)

_apps = {"list": None}
_icons = {}


def _read_info_plist(bundle_path: Path):
    plist_path = bundle_path / "Contents" / "Info.plist"
    if not plist_path.is_file():
        return None
    try:
        with plist_path.open("rb") as f:
            data = plistlib.load(f)
        return data if isinstance(data, dict) else None
    except Exception:
        return None


def _bundle_root(path_str: str):
    if not path_str:
        return None
    p = Path(os.path.expanduser(path_str))
    for candidate in (p, *p.parents):
        if candidate.suffix.lower() == ".app" and (candidate / "Contents" / "Info.plist").is_file():
            return candidate
    return None


def _app_entry(bundle: Path):
    info = _read_info_plist(bundle)
    if not info:
        return None
    exe_name = str(info.get("CFBundleExecutable") or "").strip()
    if not exe_name:
        return None
    display_name = str(
        info.get("CFBundleDisplayName")
        or info.get("CFBundleName")
        or bundle.stem
    ).strip()
    exe_path = str(bundle / "Contents" / "MacOS" / exe_name)
    return {
        "name": display_name or bundle.stem,
        "path": str(bundle),
        "process": exe_name,
        "exe": exe_path,
    }


def _scan_bundles(root: Path, depth: int = 2):
    if not root.is_dir():
        return []
    found = []
    try:
        entries = sorted(root.iterdir(), key=lambda p: p.name.lower())
    except OSError:
        return []
    for entry in entries:
        if entry.name.startswith(".") or not entry.is_dir():
            continue
        if entry.suffix.lower() == ".app":
            item = _app_entry(entry)
            if item:
                found.append(item)
        elif depth > 1:
            found.extend(_scan_bundles(entry, depth - 1))
    return found


def installed_apps():
    seen = {}
    for root in APP_DIRS:
        for item in _scan_bundles(root, depth=2):
            seen.setdefault(item["path"], item)
    items = sorted(seen.values(), key=lambda a: a["name"].lower())
    _apps["list"] = items
    return items


def _app_list():
    if _apps["list"] is None:
        installed_apps()
    return _apps["list"]


def running_processes():
    names = set()
    for p in psutil.process_iter(["name", "exe"]):
        name = (p.info.get("name") or "").strip()
        if name:
            names.add(name.lower())
        exe = (p.info.get("exe") or "").strip()
        if exe:
            names.add(os.path.basename(exe).lower())
    return names


def process_of(path, process=""):
    if process:
        return process.strip().lower()
    bundle = _bundle_root(path or "")
    if bundle:
        info = _read_info_plist(bundle)
        exe_name = str((info or {}).get("CFBundleExecutable") or "").strip()
        if exe_name:
            return exe_name.lower()
        return bundle.stem.lower()
    return os.path.basename((path or "").rstrip("/")).removesuffix(".app").lower()


def running_apps():
    running = running_processes()
    return [
        {**a, "title": a["name"]}
        for a in _app_list()
        if a["process"] and a["process"].lower() in running
    ]


def process_list():
    found = {}
    for p in psutil.process_iter(["name", "exe"]):
        name = p.info.get("name")
        if name:
            entry = found.setdefault(name, {"name": name, "count": 0, "exe": ""})
            entry["count"] += 1
            entry["exe"] = entry["exe"] or p.info.get("exe") or ""
    return sorted(found.values(), key=lambda e: e["name"].lower())


def app_icon(path, process=""):
    key = (path or "", (process or "").lower())
    if key not in _icons:
        _icons[key] = _icon(*key)
    return _icons[key]


def _icon(path, process):
    bundle = _bundle_root(path)
    if bundle is None and process:
        match = next(
            (a for a in _app_list() if a["process"].lower() == process),
            None,
        )
        if match:
            bundle = Path(match["path"])
    if bundle is None:
        return None
    resources = bundle / "Contents" / "Resources"
    if not resources.is_dir():
        return None
    info = _read_info_plist(bundle) or {}
    icon_name = str(info.get("CFBundleIconFile") or info.get("CFBundleIconName") or "").strip()
    candidates = []
    if icon_name:
        candidates.append(resources / icon_name)
        if not icon_name.lower().endswith(".icns"):
            candidates.append(resources / f"{icon_name}.icns")
    icns = next((c for c in candidates if c.is_file()), None)
    if icns is None:
        try:
            icns = next((p for p in resources.iterdir() if p.suffix.lower() == ".icns" and p.is_file()), None)
        except OSError:
            icns = None
    if icns is None:
        return None

    tmp_fd, tmp_path = tempfile.mkstemp(suffix=".png", prefix="vhub-icon-")
    os.close(tmp_fd)
    try:
        res = subprocess.run(
            ["/usr/bin/sips", "-s", "format", "png", "-Z", "128", str(icns), "--out", tmp_path],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=5,
        )
        if res.returncode != 0 or not os.path.isfile(tmp_path):
            return None
        with open(tmp_path, "rb") as f:
            data = f.read(2_000_000)
        return data or None
    except Exception:
        return None
    finally:
        try:
            os.unlink(tmp_path)
        except OSError:
            pass


def _run_osascript(script: str, *args: str, timeout: float = 5.0) -> str:
    res = subprocess.run(
        ["/usr/bin/osascript", "-e", script, *args],
        capture_output=True,
        text=True,
        timeout=timeout,
    )
    if res.returncode != 0:
        raise RuntimeError((res.stderr or res.stdout or "osascript failed").strip())
    return (res.stdout or "").strip()


def browse_program():
    try:
        return _run_osascript(
            'POSIX path of (choose file with prompt "Choose an application or program" default location (POSIX file "/Applications"))',
            timeout=60.0,
        )
    except Exception:
        return ""


def _read_volume_settings():
    raw = _run_osascript(
        "set v to get volume settings\n"
        'return ((output volume of v) as string) & "," & ((output muted of v) as string) & "," & ((input volume of v) as string)'
    )
    parts = [p.strip() for p in raw.split(",")]
    out_vol = float(parts[0]) / 100.0 if len(parts) > 0 and parts[0].isdigit() else 0.0
    out_muted = parts[1].lower() == "true" if len(parts) > 1 else False
    in_vol = float(parts[2]) / 100.0 if len(parts) > 2 and parts[2].isdigit() else 0.0
    return (
        max(0.0, min(1.0, out_vol)),
        out_muted,
        max(0.0, min(1.0, in_vol)),
        in_vol <= 0.0,
    )


def _master_volume_sync(volume=None, mute=None, *, microphone=False):
    if volume is not None:
        pct = max(0, min(100, round(float(volume) * 100)))
        prop = "input volume" if microphone else "output volume"
        _run_osascript(f"set volume {prop} {pct}")
    if mute is not None:
        if microphone:
            pct = 0 if mute else 100
            _run_osascript(f"set volume input volume {pct}")
        else:
            flag = "true" if mute else "false"
            _run_osascript(f"set volume output muted {flag}")
    out_vol, out_muted, in_vol, in_muted = _read_volume_settings()
    return (in_vol, in_muted) if microphone else (out_vol, out_muted)


async def master_volume(volume=None, mute=None, *, microphone=False):
    return await asyncio.to_thread(_master_volume_sync, volume, mute, microphone=microphone)


async def _spawn(*cmd, cwd=None):
    def _run():
        subprocess.Popen(
            list(cmd),
            cwd=cwd,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )

    await asyncio.to_thread(_run)


async def _exec_ok(*cmd):
    def _run():
        res = subprocess.run(
            list(cmd),
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
            timeout=10,
        )
        if res.returncode != 0:
            raise RuntimeError((res.stderr or f"{cmd[0]} failed").strip())

    await asyncio.to_thread(_run)


class MacOS(Plugin):
    id = "windows"
    name = "core.computer"
    icon = "monitor"
    description = "core.apps_volume_power_system_shortcuts_and"
    interval = 2
    presets = [
        slider("core.pc_volume", "volume", "windows.volume"),
        button("core.shut_down", "power", "windows.power", what="shutdown"),
        button("core.restart", "power", "windows.power", what="restart"),
        button("core.sign_out", "user", "windows.power", what="signout"),
        button("core.volume", "volume", "windows.volume_step", step=5),
        button("core.volume_2", "volume", "windows.volume_step", step=-5),
        button("core.app", "app", "windows.app", mode="toggle", path="", process=""),
        button("core.folder_or_website", "folder", "windows.open", target=""),
        button("core.command", "terminal", "windows.command", cmd=""),
    ]

    async def start(self):
        self.apps = AppWatch(process_of, running_processes)

    async def poll(self):
        out = {"running": await self.apps.state(self.host.deck)}
        try:
            out["volume"], out["muted"] = await master_volume()
        except Exception:
            pass
        try:
            _, out["mic_muted"] = await master_volume(microphone=True)
        except Exception:
            pass
        return out

    @control(
        "volume",
        "core.windows_master_volume",
        icon="volume",
        value="windows.volume",
        muted="windows.muted",
        tap="windows.mute",
    )
    async def volume(self, value):
        await master_volume(value)

    @action(
        "mute",
        "core.mute_or_unmute_the_pc",
        icon="volume",
        icon_on="volume-off",
        short="core.pc_sound",
        active="windows.muted",
    )
    async def mute(self):
        _, muted = await master_volume()
        await master_volume(None, not muted)

    @action(
        "mic_mute",
        "core.mute_or_unmute_the_pc_mic",
        icon="mic",
        icon_on="mic-off",
        short="core.mic",
        active="windows.mic_muted",
    )
    async def mic_mute(self):
        _, muted = await master_volume(microphone=True)
        await master_volume(mute=not muted, microphone=True)

    @action(
        "volume_step",
        "core.turn_the_pc_volume_up_or",
        icon="volume",
        fields=[field("step", "core.by_how_much_in_negative_to", kind="number", default=5)],
    )
    async def volume_step(self, step=5):
        level, _ = await master_volume()
        await master_volume(level + float(step) / 100.0)

    @action(
        "power",
        "core.shut_down_restart_or_sign_out",
        icon="power",
        fields=[
            field(
                "what",
                "core.action",
                kind="select",
                default="shutdown",
                choices=[
                    ["shutdown", "core.shut_down"],
                    ["restart", "core.restart"],
                    ["hibernate", "core.hibernate"],
                    ["signout", "core.sign_out"],
                ],
            ),
        ],
    )
    async def power(self, what="shutdown"):
        if what == "hibernate":
            await _exec_ok("/usr/bin/pmset", "sleepnow")
            return
        script = {
            "shutdown": 'tell application "System Events" to shut down',
            "restart": 'tell application "System Events" to restart',
            "signout": 'tell application "System Events" to log out',
        }.get(what)
        if not script:
            raise ValueError(f"unsupported power action: {what}")
        await asyncio.to_thread(_run_osascript, script)

    @action("screen_off", "core.turn_off_the_displays", icon="monitor", short="core.screen_off")
    async def screen_off(self):
        await _exec_ok("/usr/bin/pmset", "displaysleepnow")

    @action("screenshot", "core.capture_part_of_the_screen", icon="camera", short="core.screenshot_2")
    async def screenshot(self):
        await _spawn("/usr/sbin/screencapture", "-ic")

    @action("desktop", "core.show_the_desktop", icon="monitor", short="core.desktop")
    async def desktop(self):
        await asyncio.to_thread(
            _run_osascript,
            'tell application "System Events" to set visible of every process whose visible is true to false',
        )

    @action("close_window", "core.close_the_active_window", icon="x", short="core.close_window")
    async def close_window(self):
        await asyncio.to_thread(
            _run_osascript,
            'tell application "System Events" to keystroke "w" using command down',
        )

    @action("task_manager", "core.open_task_manager", icon="cpu", short="core.task_manager")
    async def task_manager(self):
        await _spawn("/usr/bin/open", "-a", "Activity Monitor")

    @action("explorer", "core.open_file_explorer", icon="folder", short="core.file_explorer")
    async def explorer(self):
        await _spawn("/usr/bin/open", str(Path.home()))

    @action(
        "settings",
        "core.open_a_windows_settings_page",
        icon="settings",
        short="core.settings",
        fields=[field("page", "core.page", kind="select", choices=SETTINGS_PAGES, default="")],
    )
    async def open_settings(self, page=""):
        url = APPLE_SETTINGS_PANES.get(page, APPLE_SETTINGS_PANES[""])
        await _spawn("/usr/bin/open", url)

    @action("recycle", "core.empty_recycle_bin", icon="trash", short="core.empty_recycle_bin")
    async def recycle(self):
        await asyncio.to_thread(_run_osascript, 'tell application "Finder" to empty trash')

    @action(
        "app",
        "core.open_or_close_an_app",
        icon="app",
        active="windows.running.{process|lower}",
        fields=[
            field("path", "core.program", kind="app"),
            field("args", "core.arguments", advanced=True),
            field("process", "core.process_name", kind="process", advanced=True, help="core.used_to_tell_whether_the_app"),
            field(
                "mode",
                "core.if_the_app_is_already_open",
                kind="select",
                default="toggle",
                choices=[
                    ["toggle", "core.close_it"],
                    ["open", "core.leave_it_as_is_open_only"],
                    ["close", "core.close_it_never_open_it"],
                ],
            ),
        ],
    )
    async def app(self, path="", args="", process="", mode="toggle"):
        name = await asyncio.to_thread(process_of, path, process)
        running = bool(name) and name in await asyncio.to_thread(running_processes)
        self.apps.changed()
        if mode == "close" or (mode == "toggle" and running):
            if name:
                await asyncio.to_thread(self._kill, name)
            return
        expanded = os.path.expanduser(os.path.expandvars(path or ""))
        extra = shlex.split(args) if args else []
        if not expanded:
            raise ValueError(i18n.t("core.app_not_found_path", path=path))
        if expanded.endswith(".app"):
            cmd = ["/usr/bin/open", "-a", expanded]
            if extra:
                cmd += ["--args", *extra]
            await _spawn(*cmd)
        elif os.access(expanded, os.X_OK) and not os.path.isdir(expanded):
            await _spawn(expanded, *extra, cwd=os.path.dirname(expanded) or None)
        else:
            await _spawn("/usr/bin/open", expanded)

    @staticmethod
    def _kill(name):
        for p in psutil.process_iter(["name", "exe"]):
            pname = (p.info.get("name") or "").lower()
            exe_name = os.path.basename(p.info.get("exe") or "").lower()
            if name in (pname, exe_name):
                try:
                    p.terminate()
                except psutil.Error:
                    pass

    @action(
        "open",
        "core.open_a_file_folder_or_website",
        icon="folder",
        fields=[field("target", "core.path_or_address", help="core.examples_c_games_https_twitch_tv")],
    )
    async def open(self, target=""):
        await _spawn("/usr/bin/open", os.path.expanduser(os.path.expandvars(target)))

    @action(
        "command",
        "core.run_a_command",
        icon="terminal",
        fields=[
            field("cmd", "core.command", kind="textarea"),
            field("admin", "core.run_as_administrator", kind="bool", default=False, help="core.linux_asks_for_the_password_once"),
        ],
    )
    async def command(self, cmd="", admin=False):
        if admin:
            escaped = (cmd or "").replace("\\", "\\\\").replace('"', '\\"')
            await asyncio.to_thread(_run_osascript, f'do shell script "{escaped}" with administrator privileges', timeout=120.0)
            return
        await asyncio.to_thread(
            subprocess.Popen,
            cmd,
            shell=True,
            cwd=str(Path.home()),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )

    @action("lock", "core.lock_the_pc", icon="lock", short="core.lock")
    async def lock(self):
        await asyncio.to_thread(
            _run_osascript,
            'tell application "System Events" to keystroke "q" using {control down, command down}',
        )

    @action("sleep", "core.put_the_pc_to_sleep", icon="moon", short="core.sleep")
    async def sleep(self):
        await _exec_ok("/usr/bin/pmset", "sleepnow")
