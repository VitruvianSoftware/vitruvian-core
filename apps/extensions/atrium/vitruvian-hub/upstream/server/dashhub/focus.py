import asyncio
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from dataclasses import dataclass

import psutil

HOSTS = {"applicationframehost.exe"}
SHELL = {"progman", "workerw", "shell_traywnd", "shell_secondarytraywnd", "windows.ui.core.corewindow"}
RETRY = 60
EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, WINEVENT_OUTOFCONTEXT = 0x0003, 0x0016, 0x0017, 0
WAKES = re.compile(r'^(activewindow|fullscreen)>>|"change":\s*"(focus|fullscreen_mode)"|^_NET_ACTIVE_WINDOW')
KWIN_NAME = "dashhub-focus"
KWIN_SCRIPT = """
var active = null;
function publish() {
  callDBus("com.dashhub.Focus", "/Focus", "com.dashhub.Focus", "Active",
    active ? String(active.pid) : "0", active ? String(active.resourceClass) : "",
    active ? Boolean(active.fullScreen) : false);
}
function send(w) {
  if (active && active.fullScreenChanged) active.fullScreenChanged.disconnect(publish);
  active = w;
  if (active && active.fullScreenChanged) active.fullScreenChanged.connect(publish);
  publish();
}
(workspace.windowActivated || workspace.clientActivated).connect(send);
send(workspace.activeWindow || workspace.activeClient);
"""

_state = {"unknown_until": 0, "kwin": None, "kwin_bus": None}


@dataclass(frozen=True)
class Window:
    app: str = ""
    fullscreen: bool | None = None


def app_name(name):
    return re.sub(r"\.(exe|app)$", "", re.split(r"[/\\]", (name or "").strip().lower())[-1])


def bundle_name(executable):
    bundle, marker, _ = (executable or "").rpartition(".app/Contents/MacOS/")
    return bundle.rsplit("/", 1)[-1] if marker else ""


def name_of(pid):
    try:
        if not pid or int(pid) <= 0:
            return ""
        process = psutil.Process(int(pid))
        if sys.platform == "darwin":
            try:
                bundle = bundle_name(process.exe())
                if bundle:
                    return bundle.lower()
            except (psutil.Error, OSError):
                pass
        return (process.name() or "").lower()
    except (psutil.Error, OSError, ValueError, TypeError):
        return ""


def running_names():
    mac = sys.platform == "darwin"
    return {app_name((bundle_name(p.info.get("exe")) if mac else "") or p.info["name"])
            for p in psutil.process_iter(["name", "exe"] if mac else ["name"])} - {""}


class LaunchWatch:
    def __init__(self):
        self.watched = set()
        self.running = set()
        self.events = {}

    def update(self, watched, running):
        current = watched & running
        now = time.time_ns() // 1_000_000
        self.events = {app: now if app in current and app in self.watched and app not in self.running
                       else self.events.get(app, 0) for app in watched}
        self.watched, self.running = watched, current
        return self.events


def xprop_window(text):
    m = re.search(r"window id # (0x[0-9a-f]+)", text or "", re.I)
    return m.group(1) if m and int(m.group(1), 16) else ""


def xprop_pid(text):
    m = re.search(r"_NET_WM_PID\(CARDINAL\) = (\d+)", text or "")
    return int(m.group(1)) if m else 0


def _json_object(text):
    try:
        data = json.loads(text or "{}")
        return data if isinstance(data, dict) else {}
    except ValueError:
        return {}


def sway_window(text):
    todo = [_json_object(text)]
    while todo:
        node = todo.pop()
        if not isinstance(node, dict):
            continue
        if node.get("focused") and node.get("pid"):
            return node
        todo += (node.get("nodes") or []) + (node.get("floating_nodes") or [])
    return {}


def lsappinfo_pid(text):
    m = re.search(r'"pid"\s*=\s*(\d+)', text or "")
    return int(m.group(1)) if m else 0


def backend(env=None, platform=None):
    env, platform = os.environ if env is None else env, platform or sys.platform
    if platform == "win32":
        return "windows"
    if platform == "darwin":
        return "mac"
    if not platform.startswith("linux"):
        return None
    if env.get("HYPRLAND_INSTANCE_SIGNATURE"):
        return "hyprland"
    if env.get("SWAYSOCK"):
        return "sway"
    desktop = env.get("XDG_CURRENT_DESKTOP", "").upper()
    if env.get("XDG_SESSION_TYPE") == "wayland" or (env.get("WAYLAND_DISPLAY") and env.get("XDG_SESSION_TYPE") != "x11"):
        return "kwin" if "KDE" in desktop else "gnome" if "GNOME" in desktop else None
    return "x11" if env.get("DISPLAY") else None


def _run(*args):
    try:
        out = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=2)
        return out.stdout if out.returncode == 0 else ""
    except (OSError, subprocess.SubprocessError):
        return ""


def fills_monitor(window, monitor):
    return all(abs(a - b) <= 2 for a, b in zip(window, monitor))


def is_fullscreen(cls, caption, maximized, window, monitor):
    return cls.lower() not in SHELL and not (caption and maximized) and fills_monitor(window, monitor)


def _windows(fullscreen):
    import win32api
    import win32con
    import win32gui
    import win32process

    try:
        window = win32gui.GetForegroundWindow()
        if not window:
            return Window()
        pid = win32process.GetWindowThreadProcessId(window)[1]
        name = name_of(pid)
        if name in HOSTS:
            others = []

            def each(child, _):
                owner = win32process.GetWindowThreadProcessId(child)[1]
                if owner != pid:
                    others.append(owner)
                return True

            try:
                win32gui.EnumChildWindows(window, each, None)
            except Exception:
                pass
            name = next((n for n in map(name_of, others) if n), name)
        full = None
        if fullscreen and name:
            try:
                monitor = win32api.MonitorFromWindow(window, win32con.MONITOR_DEFAULTTONEAREST)
                bounds = win32api.GetMonitorInfo(monitor)["Monitor"]
                caption = win32gui.GetWindowLong(window, win32con.GWL_STYLE) & win32con.WS_CAPTION
                maximized = win32gui.GetWindowPlacement(window)[1] == win32con.SW_SHOWMAXIMIZED
                full = is_fullscreen(win32gui.GetClassName(window), caption, maximized, win32gui.GetWindowRect(window), bounds)
            except Exception:
                pass
        return Window(name, full)
    except Exception:
        return Window()


def _mac(fullscreen):
    front = _run("lsappinfo", "front").strip()
    if not front:
        return None
    pid = lsappinfo_pid(_run("lsappinfo", "info", "-only", "pid", front))
    name = name_of(pid)
    if not fullscreen or not name:
        return Window(name)
    full = _run("osascript", "-e", 'tell application "System Events"', "-e",
                f'get value of attribute "AXFullScreen" of front window of (first application process whose unix id is {pid})',
                "-e", "end tell").strip()
    return Window(name, {"true": True, "false": False}.get(full))


def _x11(fullscreen):
    if shutil.which("xprop"):
        window = xprop_window(_run("xprop", "-root", "_NET_ACTIVE_WINDOW"))
        if not window:
            return Window()
        props = _run("xprop", "-id", window, "_NET_WM_PID", "_NET_WM_STATE") if fullscreen else _run("xprop", "-id", window, "_NET_WM_PID")
        return Window(name_of(xprop_pid(props)), "_NET_WM_STATE_FULLSCREEN" in props if fullscreen and props else None)
    if shutil.which("xdotool"):
        return Window(name_of(_run("xdotool", "getactivewindow", "getwindowpid").strip()))
    return None


def _hyprland(_):
    if not shutil.which("hyprctl"):
        return None
    window = _json_object(_run("hyprctl", "activewindow", "-j"))
    full = window.get("fullscreen")
    return Window(name_of(window.get("pid")) or (window.get("class") or "").lower(),
                  full if isinstance(full, bool) else full in (2, 3) if full is not None else None)


def _sway(_):
    if not shutil.which("swaymsg"):
        return None
    window = sway_window(_run("swaymsg", "-t", "get_tree"))
    return Window(name_of(window.get("pid")) or (window.get("app_id") or "").lower(),
                  window["fullscreen_mode"] in (1, 2) if "fullscreen_mode" in window else None)


async def _gnome():
    from . import dbus

    reply = await dbus.call("org.gnome.Shell", "/org/gnome/shell/extensions/FocusedWindow",
                            "org.gnome.shell.extensions.FocusedWindow", "Get", timeout=2)
    window = _json_object(reply[0])
    return Window(name_of(window.get("pid")) or (window.get("wm_class") or "").lower(),
                  window.get("fullscreen") if isinstance(window.get("fullscreen"), bool) else None)


async def _kwin():
    from dbus_fast.service import ServiceInterface, method

    from . import dbus
    from .paths import DATA

    bus = await dbus.bus()
    if _state["kwin_bus"] is not bus:
        class Focus(ServiceInterface):
            def __init__(self):
                super().__init__("com.dashhub.Focus")

            @method()
            def Active(self, pid: "s", app: "s", fullscreen: "b"):  # noqa: F821, N802
                _state["kwin"] = Window(name_of(pid) or app.lower(), fullscreen)
                if _state.get("wake"):
                    _state["wake"]()

        bus.export("/Focus", Focus())
        await bus.request_name("com.dashhub.Focus")
        script = DATA / "focus.kwin.js"
        script.write_text(KWIN_SCRIPT, "utf-8")
        scripting = ("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting")
        await dbus.call(*scripting, "unloadScript", "s", [KWIN_NAME])
        await dbus.call(*scripting, "loadScript", "ss", [str(script), KWIN_NAME])
        await dbus.call(*scripting, "start")
        _state["kwin_bus"], _state["kwin"] = bus, _state["kwin"] or Window()
    return _state["kwin"]


def poll_every(interval):
    # These spawn a process per check. On Linux, watch() still reports a new window in front at once.
    return max(interval, 1) if backend() in ("mac", "x11", "hyprland", "sway") else interval


def wakes(line):
    return bool(WAKES.search(line))


def _windows_watch(wake):
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.windll.user32
    hook = ctypes.WINFUNCTYPE(None, wintypes.HANDLE, wintypes.DWORD, wintypes.HWND, wintypes.LONG, wintypes.LONG,
                              wintypes.DWORD, wintypes.DWORD)(lambda *_: wake())
    for first, last in ((EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)):
        user32.SetWinEventHook(first, last, None, hook, 0, 0, WINEVENT_OUTOFCONTEXT)
    msg = wintypes.MSG()
    while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
        pass


async def _lines(kind):
    if kind == "hyprland":
        sig, runtime = os.environ.get("HYPRLAND_INSTANCE_SIGNATURE", ""), os.environ.get("XDG_RUNTIME_DIR", "")
        path = next((p for p in (f"{runtime}/hypr/{sig}/.socket2.sock", f"/tmp/hypr/{sig}/.socket2.sock") if os.path.exists(p)), None)
        if not path:
            return
        reader, writer = await asyncio.open_unix_connection(path)
        try:
            while line := await reader.readline():
                yield line.decode(errors="ignore")
        finally:
            writer.close()
        return
    args = {"x11": ("xprop", "-spy", "-root", "_NET_ACTIVE_WINDOW"), "sway": ("swaymsg", "-t", "subscribe", "-m", '["window"]')}.get(kind)
    if not args or not shutil.which(args[0]):
        return
    proc = await asyncio.create_subprocess_exec(*args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        while line := await proc.stdout.readline():
            yield line.decode(errors="ignore")
    finally:
        if proc.returncode is None:
            proc.kill()


async def watch(wake):
    kind = backend()
    _state["wake"] = wake
    if kind == "windows":
        threading.Thread(target=_windows_watch, args=(wake,), daemon=True, name="focus-watch").start()
        return
    if kind not in ("x11", "sway", "hyprland"):
        return
    while True:
        try:
            async for line in _lines(kind):
                if wakes(line):
                    wake()
        except Exception:
            pass
        await asyncio.sleep(RETRY)


async def foreground(fullscreen=False):
    if time.monotonic() < _state["unknown_until"]:
        return None
    kind = backend()
    try:
        if kind in ("gnome", "kwin"):
            window = await (_gnome() if kind == "gnome" else _kwin())
        elif kind:
            window = await asyncio.to_thread({"windows": _windows, "mac": _mac, "x11": _x11, "hyprland": _hyprland, "sway": _sway}[kind], fullscreen)
        else:
            window = None
    except Exception:
        window = None
    if window is None:
        _state["unknown_until"] = time.monotonic() + RETRY
    return window
