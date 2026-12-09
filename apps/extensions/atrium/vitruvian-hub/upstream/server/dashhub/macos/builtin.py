"""macOS computer actions. Preserve the existing windows.* action namespace."""
import asyncio
import ctypes
import plistlib
import shlex
import struct
import subprocess
import sys
import threading
from pathlib import Path

import psutil
import objc
from AppKit import NSWorkspace, NSBitmapImageRep, NSPNGFileType

from .. import xdg
from . import input as minput
from ..api import Plugin, action, button, control, field, slider
from ..appwatch import AppWatch


def _run(*args, timeout=5):
    result = subprocess.run(args, capture_output=True, text=True, timeout=timeout, env=xdg.clean_env())
    if result.returncode:
        raise RuntimeError(result.stderr.strip() or f"{args[0]} failed")
    return result.stdout.strip()


def _script(script):
    return _run("/usr/bin/osascript", "-e", script)


def _bundle(path):
    try:
        with (Path(path) / "Contents" / "Info.plist").open("rb") as f:
            return plistlib.load(f)
    except (OSError, ValueError, plistlib.InvalidFileException):
        return {}


def process_of(path, process=""):
    if process:
        return process.lower()
    info = _bundle(path or "")
    return str(info.get("CFBundleIdentifier") or info.get("CFBundleExecutable") or Path(path or "").stem).lower()


def _entry(path):
    info = _bundle(path)
    name = info.get("CFBundleDisplayName") or info.get("CFBundleName") or Path(path).stem
    return {"name": str(name), "path": str(path), "process": process_of(path), "exe": str(path)}


def installed_apps():
    apps = {}
    for root in (Path("/Applications"), Path("/System/Applications"), Path.home() / "Applications"):
        if not root.is_dir():
            continue
        for path in sorted(root.glob("*.app")) + sorted(root.glob("*/*.app")):
            item = _entry(path)
            if item["process"]:
                apps.setdefault(item["process"], item)
    return sorted(apps.values(), key=lambda a: a["name"].casefold())


def _running():
    with objc.autorelease_pool():
        out = []
        for app in NSWorkspace.sharedWorkspace().runningApplications():
            url = app.bundleURL()
            if url is None:
                continue
            path = str(url.path())
            if not path.endswith(".app"):
                continue
            item = _entry(path)
            item["name"] = str(app.localizedName() or item["name"])
            item["title"] = item["name"]
            item["pid"] = int(app.processIdentifier())
            out.append(item)
        return out


def running_apps():
    return [{k:v for k,v in app.items() if k != "pid"} for app in _running()]


def running_processes():
    names = {app["process"] for app in _running()}
    names.update((p.info["name"] or "").lower() for p in psutil.process_iter(["name"]))
    return names


def process_list():
    found = {}
    for p in psutil.process_iter(["name", "exe"]):
        name = p.info["name"]
        if name:
            item = found.setdefault(name, {"name":name,"count":0,"exe":""})
            item["count"] += 1
            item["exe"] = item["exe"] or p.info["exe"] or ""
    return sorted(found.values(), key=lambda item:item["name"].casefold())


def app_icon(path, process=""):
    if not path and process:
        path = next((a["path"] for a in installed_apps() if a["process"] == process.lower()), "")
    if not path or not Path(path).exists():
        return None
    with objc.autorelease_pool():
        icon = NSWorkspace.sharedWorkspace().iconForFile_(path)
        rep = NSBitmapImageRep.imageRepWithData_(icon.TIFFRepresentation())
        if rep is None:
            return None
        return bytes(rep.representationUsingType_properties_(NSPNGFileType, {}))


def browse_program():
    # The OS owns this file chooser; no shell interpolation.
    try:
        return _run('/usr/bin/osascript', '-e', 'POSIX path of (choose application as alias)', timeout=120).rstrip("/")
    except (RuntimeError, OSError, subprocess.SubprocessError):
        return ""


COREAUDIO_FRAMEWORK = "/System/Library/Frameworks/CoreAudio.framework/CoreAudio"


def _fourcc(code):
    return struct.unpack(">I", code.encode("ascii"))[0]


_K_AUDIO_OBJECT_SYSTEM_OBJECT = 1
_K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL = _fourcc("glob")
_K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT = _fourcc("outp")
_K_AUDIO_OBJECT_PROPERTY_SCOPE_INPUT = _fourcc("inpt")
_K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE = _fourcc("dOut")
_K_AUDIO_HARDWARE_PROPERTY_DEFAULT_INPUT_DEVICE = _fourcc("dIn ")
_K_AUDIO_HARDWARE_SERVICE_DEVICE_PROPERTY_VIRTUAL_MAIN_VOLUME = _fourcc("vmvc")
_K_AUDIO_DEVICE_PROPERTY_VOLUME_SCALAR = _fourcc("volm")
_K_AUDIO_DEVICE_PROPERTY_MUTE = _fourcc("mute")


class _AudioObjectPropertyAddress(ctypes.Structure):
    _fields_ = [
        ("mSelector", ctypes.c_uint32),
        ("mScope", ctypes.c_uint32),
        ("mElement", ctypes.c_uint32),
    ]


_coreaudio_cached = False
_coreaudio_handle = None


def _coreaudio_lib():
    global _coreaudio_cached, _coreaudio_handle
    if _coreaudio_cached:
        return _coreaudio_handle
    _coreaudio_cached = True
    if sys.platform != "darwin":
        return None
    try:
        lib = ctypes.CDLL(COREAUDIO_FRAMEWORK)
        lib.AudioObjectHasProperty.argtypes = [
            ctypes.c_uint32,
            ctypes.POINTER(_AudioObjectPropertyAddress),
        ]
        lib.AudioObjectHasProperty.restype = ctypes.c_ubyte
        lib.AudioObjectGetPropertyData.argtypes = [
            ctypes.c_uint32,
            ctypes.POINTER(_AudioObjectPropertyAddress),
            ctypes.c_uint32,
            ctypes.c_void_p,
            ctypes.POINTER(ctypes.c_uint32),
            ctypes.c_void_p,
        ]
        lib.AudioObjectGetPropertyData.restype = ctypes.c_int32
        _coreaudio_handle = lib
    except OSError:
        _coreaudio_handle = None
    return _coreaudio_handle


def _ca_default_device(ca, selector):
    dev = ctypes.c_uint32(0)
    size = ctypes.c_uint32(ctypes.sizeof(dev))
    addr = _AudioObjectPropertyAddress(selector, _K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL, 0)
    status = ca.AudioObjectGetPropertyData(
        _K_AUDIO_OBJECT_SYSTEM_OBJECT,
        ctypes.byref(addr),
        0,
        None,
        ctypes.byref(size),
        ctypes.byref(dev),
    )
    if status != 0 or dev.value == 0:
        return None
    return dev.value


def _ca_scalar_volume(ca, dev, scope):
    for sel, elem in (
        (_K_AUDIO_HARDWARE_SERVICE_DEVICE_PROPERTY_VIRTUAL_MAIN_VOLUME, 0),
        (_K_AUDIO_DEVICE_PROPERTY_VOLUME_SCALAR, 0),
        (_K_AUDIO_DEVICE_PROPERTY_VOLUME_SCALAR, 1),
    ):
        addr = _AudioObjectPropertyAddress(sel, scope, elem)
        if not ca.AudioObjectHasProperty(dev, ctypes.byref(addr)):
            continue
        val = ctypes.c_float(0.0)
        size = ctypes.c_uint32(ctypes.sizeof(val))
        status = ca.AudioObjectGetPropertyData(
            dev, ctypes.byref(addr), 0, None, ctypes.byref(size), ctypes.byref(val)
        )
        if status == 0:
            return round(max(0.0, min(1.0, float(val.value))) * 100) / 100.0
    return None


def _ca_mute(ca, dev, scope):
    for elem in (0, 1):
        addr = _AudioObjectPropertyAddress(_K_AUDIO_DEVICE_PROPERTY_MUTE, scope, elem)
        if not ca.AudioObjectHasProperty(dev, ctypes.byref(addr)):
            continue
        val = ctypes.c_uint32(0)
        size = ctypes.c_uint32(ctypes.sizeof(val))
        status = ca.AudioObjectGetPropertyData(
            dev, ctypes.byref(addr), 0, None, ctypes.byref(size), ctypes.byref(val)
        )
        if status == 0:
            return bool(val.value)
    return None


def _coreaudio_volume_state(lib=None):
    ca = lib if lib is not None else _coreaudio_lib()
    if ca is None:
        return None
    out_dev = _ca_default_device(ca, _K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE)
    in_dev = _ca_default_device(ca, _K_AUDIO_HARDWARE_PROPERTY_DEFAULT_INPUT_DEVICE)
    level = _ca_scalar_volume(ca, out_dev, _K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT) if out_dev else None
    muted = _ca_mute(ca, out_dev, _K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT) if out_dev else None
    if level is not None and muted is None:
        muted = False
    mic = _ca_scalar_volume(ca, in_dev, _K_AUDIO_OBJECT_PROPERTY_SCOPE_INPUT) if in_dev else None
    return (level, muted, mic)


def volume_state():
    native = _coreaudio_volume_state()
    if native is not None:
        return native
    level, muted, mic = _script('set v to get volume settings\nreturn (output volume of v as text) & "|" & (output muted of v as text) & "|" & (input volume of v as text)').split("|")
    return (float(level) / 100 if level not in ("missing value", "") else None,
            {"true": True, "false": False}.get(muted),
            float(mic) / 100 if mic not in ("missing value", "") else None)


def set_volume(value):
    percent = round(min(1, max(0, float(value))) * 100)
    _script(f"set volume output volume {percent}")


def set_mute(muted):
    _script("set volume output muted " + ("true" if muted else "false"))


_mic_previous = 0.5
_audio_lock = threading.RLock()


def _master_volume(volume=None, mute=None, *, microphone=False):
    global _mic_previous
    with _audio_lock:
        level, muted, mic = volume_state()
        if microphone:
            if mic is None:
                raise RuntimeError("The default input does not expose a software volume")
            if mic > 0:
                _mic_previous = mic
            if volume is not None:
                _script(f"set volume input volume {round(min(1, max(0, float(volume))) * 100)}")
            if mute is not None:
                _script(f"set volume input volume {0 if mute else round(_mic_previous * 100)}")
            _, _, mic = volume_state()
            if mic is None:
                raise RuntimeError("The default input does not expose a software volume")
            return mic, mic == 0
        if level is None or muted is None:
            raise RuntimeError("The default output does not expose software volume or mute")
        if volume is not None:
            set_volume(volume)
        if mute is not None:
            set_mute(mute)
        if volume is not None or mute is not None:
            level, muted, _ = volume_state()
        return level, muted


async def master_volume(volume=None, mute=None, *, microphone=False):
    return await asyncio.to_thread(_master_volume, volume, mute, microphone=microphone)


def volume_key(key):
    level, muted, _ = volume_state()
    if level is None or muted is None:
        raise RuntimeError("The default output does not expose software volume or mute")
    if key == "volumemute":
        set_mute(not muted)
    else:
        set_volume(level + (0.0625 if key == "volumeup" else -0.0625))


def _close(name):
    if not name or name in ("com.dashhub.desktop", "dashhub", "dashhub-server"):
        raise ValueError("Select an application other than DashHub")
    with objc.autorelease_pool():
        for app in NSWorkspace.sharedWorkspace().runningApplications():
            bundle = str(app.bundleIdentifier() or "").lower()
            executable = app.executableURL()
            exe = Path(str(executable.path())).name.lower() if executable else ""
            if name in (bundle, exe) and not app.terminate():
                raise RuntimeError("The application refused to quit")


class MacOS(Plugin):
    id = "windows"
    name = "core.computer"
    icon = "monitor"
    description = "core.apps_volume_power_system_shortcuts_and"
    interval = 2
    presets = [slider("core.pc_volume","volume","windows.volume"),
               button("core.shut_down", "power", "windows.power", what="shutdown"),
               button("core.restart", "power", "windows.power", what="restart"),
               button("core.sign_out", "user", "windows.power", what="signout"),
               button("core.volume", "volume", "windows.volume_step", step=5),
               button("core.volume_2", "volume", "windows.volume_step", step=-5),
               button("core.app","app","windows.app",mode="toggle",path="",process=""),
               button("core.folder_or_website","folder","windows.open",target=""),
               button("core.command","terminal","windows.command",cmd="")]

    async def start(self):
        self.apps = AppWatch(process_of, running_processes)

    async def poll(self):
        out = {"running": await self.apps.state(self.host.deck)}
        try:
            level, muted, mic = await asyncio.to_thread(volume_state)
            if level is not None and muted is not None:
                out.update(volume=level, muted=muted)
            if mic is not None:
                out["mic_muted"] = mic == 0
        except (OSError, ValueError, RuntimeError, subprocess.SubprocessError):
            pass
        return out

    @control("volume","core.windows_master_volume",icon="volume",value="windows.volume",muted="windows.muted",tap="windows.mute")
    async def volume(self,value):
        await master_volume(value)

    @action("mute","core.mute_or_unmute_the_pc",icon="volume",icon_on="volume-off",short="core.pc_sound",active="windows.muted")
    async def mute(self):
        _, muted = await master_volume()
        await master_volume(mute=not muted)

    @action("mic_mute","core.mute_or_unmute_the_pc_mic",icon="mic",icon_on="mic-off",short="core.mic",active="windows.mic_muted")
    async def mic_mute(self):
        _, muted = await master_volume(microphone=True)
        await master_volume(mute=not muted, microphone=True)

    @action("volume_step","core.turn_the_pc_volume_up_or",icon="volume",fields=[field("step","core.by_how_much_in_negative_to",kind="number",default=5)])
    async def volume_step(self,step=5):
        level, _ = await master_volume()
        await self.volume(level + float(step)/100)

    @action("app","core.open_or_close_an_app",icon="app",active="windows.running.{process|lower}",fields=[
        field("path","core.program",kind="app"),field("args","core.arguments",advanced=True),
        field("process","core.process_name",kind="process",advanced=True),
        field("mode","core.if_the_app_is_already_open",kind="select",default="toggle",choices=[["toggle","core.close_it"],["open","core.leave_it_as_is_open_only"],["close","core.close_it_never_open_it"]])])
    async def app(self,path="",args="",process="",mode="toggle"):
        name = process_of(path,process)
        running = name in await asyncio.to_thread(running_processes)
        self.apps.changed()
        if mode == "close" or (mode == "toggle" and running):
            await asyncio.to_thread(_close,name)
        elif mode == "open" and running:
            return
        elif mode in ("open","toggle") and path:
            target = str(Path(path).expanduser().resolve())
            if not target.endswith(".app") or not Path(target).is_dir():
                raise ValueError("Choose a macOS .app bundle")
            extra = shlex.split(args) if args else []
            await asyncio.to_thread(_run,"/usr/bin/open","-a",target,* (["--args",*extra] if extra else []))
        else:
            raise ValueError("Choose an application and valid action")

    @action("open","core.open_a_file_folder_or_website",icon="folder",fields=[field("target","core.path_or_address")])
    async def open(self,target=""):
        if not target:
            raise ValueError("Choose a file or URL")
        target = target if target.startswith(("http://","https://")) else str(Path(target).expanduser().resolve())
        await asyncio.to_thread(_run,"/usr/bin/open",target)

    @action("command","core.run_a_command",icon="terminal",fields=[field("cmd","core.command",kind="textarea"),field("admin","core.run_as_administrator",kind="bool",default=False)])
    async def command(self,cmd="",admin=False):
        if admin:
            raise RuntimeError("Elevated commands are not supported on macOS")
        if cmd:
            xdg.spawn(cmd,shell=True,cwd=str(Path.home()))

    @action("lock","core.lock_the_pc",icon="lock",short="core.lock")
    async def lock(self):
        await asyncio.to_thread(minput.hotkey,"ctrl+cmd+q")

    @action("sleep","core.put_the_pc_to_sleep",icon="moon",short="core.sleep")
    async def sleep(self):
        await asyncio.to_thread(_run,"/usr/bin/pmset","sleepnow")

    @action("screen_off","core.turn_off_the_displays",icon="monitor",short="core.screen_off")
    async def screen_off(self):
        await asyncio.to_thread(_run,"/usr/bin/pmset","displaysleepnow")

    @action("screenshot","core.capture_part_of_the_screen",icon="camera",short="core.screenshot_2")
    async def screenshot(self):
        await asyncio.to_thread(minput.hotkey,"cmd+shift+4")

    @action("desktop","core.show_the_desktop",icon="monitor",short="core.desktop")
    async def desktop(self):
        await asyncio.to_thread(minput.hotkey,"f11")

    @action("close_window","core.close_the_active_window",icon="x",short="core.close_window")
    async def close_window(self):
        await asyncio.to_thread(minput.hotkey,"cmd+w")

    @action("task_manager","core.open_task_manager",icon="cpu",short="core.task_manager")
    async def task_manager(self):
        await asyncio.to_thread(_run,"/usr/bin/open","-a","Activity Monitor")

    @action("explorer","core.open_file_explorer",icon="folder",short="core.file_explorer")
    async def explorer(self):
        await asyncio.to_thread(_run,"/usr/bin/open",str(Path.home()))

    @action("settings","core.open_a_windows_settings_page",icon="settings",short="core.settings",fields=[
        field("page","core.page",kind="select",default="",choices=[["","core.home"],["accessibility","Accessibility"],["automation","Automation"],["network","core.network"],["sound","core.sound"]])])
    async def open_settings(self,page=""):
        urls = {"accessibility":"x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
                "automation":"x-apple.systempreferences:com.apple.preference.security?Privacy_Automation",
                "network":"x-apple.systempreferences:com.apple.Network-Settings.extension",
                "sound":"x-apple.systempreferences:com.apple.Sound-Settings.extension"}
        if page in urls:
            await asyncio.to_thread(_run,"/usr/bin/open",urls[page])
        else:
            await asyncio.to_thread(_run,"/usr/bin/open","-a","System Settings")

    @action("power","core.shut_down_restart_or_sign_out",icon="power",fields=[
        field("what","core.action",kind="select",default="shutdown",choices=[["shutdown","core.shut_down"],["restart","core.restart"],["signout","core.sign_out"]])])
    async def power(self,what="shutdown"):
        commands = {"shutdown":"shut down","restart":"restart","signout":"log out"}
        if what not in commands:
            raise ValueError("Unsupported macOS power action")
        await asyncio.to_thread(_script, 'tell application "System Events" to ' + commands[what])

    @action("recycle","core.empty_recycle_bin",icon="trash",short="core.empty_recycle_bin")
    async def recycle(self):
        await asyncio.to_thread(_script, 'tell application "Finder" to empty trash')

