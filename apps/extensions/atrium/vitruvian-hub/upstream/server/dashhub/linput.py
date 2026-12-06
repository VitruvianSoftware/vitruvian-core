import configparser
import ctypes
import ctypes.util
import fcntl
import json
import os
import re
import struct
import subprocess
import threading
import time
from pathlib import Path

from .xdg import clean_env, run, which

EV_SYN, EV_KEY, EV_REL, EV_ABS = 0, 1, 2, 3
REL_X, REL_Y, REL_WHEEL = 0, 1, 8
ABS_X, ABS_Y = 0, 1
BTN = {"left": 0x110, "right": 0x111, "middle": 0x112}
UI_SET_EVBIT, UI_SET_KEYBIT, UI_SET_RELBIT, UI_SET_ABSBIT = (
    0x40045564,
    0x40045565,
    0x40045566,
    0x40045567,
)
UI_DEV_SETUP, UI_ABS_SETUP, UI_DEV_CREATE = 0x405C5503, 0x401C5504, 0x5501
ABS_RANGE = 32767
EVENT = struct.Struct("llHHi")

KEY = {
    "ctrl": 29,
    "control": 29,
    "shift": 42,
    "alt": 56,
    "altgr": 100,
    "win": 125,
    "super": 125,
    "meta": 125,
    "cmd": 125,
    "enter": 28,
    "return": 28,
    "esc": 1,
    "escape": 1,
    "space": 57,
    "tab": 15,
    "backspace": 14,
    "delete": 111,
    "del": 111,
    "insert": 110,
    "home": 102,
    "end": 107,
    "pageup": 104,
    "pagedown": 109,
    "up": 103,
    "down": 108,
    "left": 105,
    "right": 106,
    "printscreen": 99,
    "print": 99,
    "pause": 119,
    "capslock": 58,
    "menu": 127,
    "volumeup": 115,
    "volumedown": 114,
    "volumemute": 113,
    "medianext": 163,
    "mediaprev": 165,
    "mediaplay": 164,
    "mediastop": 166,
}
FKEYS = [59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 87, 88] + list(range(183, 195))
NUMPAD = [82, 79, 80, 81, 75, 76, 77, 71, 72, 73]
DIGITS = {str(d): 2 + (d - 1) % 10 for d in range(1, 11)} | {"0": 11}
QWERTY = (
    dict(zip("qwertyuiop", range(16, 26)))
    | dict(zip("asdfghjkl", range(30, 39)))
    | dict(zip("zxcvbnm", range(44, 51)))
)
SHIFT, ALTGR = 42, 100

_lock = threading.Lock()
_devices = {}
_layout = None


def _ioctl(fd, request, arg):
    fcntl.ioctl(fd, request, arg)


def _device(kind):
    if kind in _devices:
        return _devices[kind]
    try:
        fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
    except PermissionError:
        raise RuntimeError("/dev/uinput: permission denied (see docs/LINUX.md)")
    if kind == "keyboard":
        _ioctl(fd, UI_SET_EVBIT, EV_KEY)
        for code in range(1, 256):
            _ioctl(fd, UI_SET_KEYBIT, code)
    elif kind == "mouse":
        _ioctl(fd, UI_SET_EVBIT, EV_KEY)
        _ioctl(fd, UI_SET_EVBIT, EV_REL)
        for code in BTN.values():
            _ioctl(fd, UI_SET_KEYBIT, code)
        for code in (REL_X, REL_Y, REL_WHEEL):
            _ioctl(fd, UI_SET_RELBIT, code)
    else:
        _ioctl(fd, UI_SET_EVBIT, EV_KEY)
        _ioctl(fd, UI_SET_EVBIT, EV_ABS)
        for code in BTN.values():
            _ioctl(fd, UI_SET_KEYBIT, code)
        for code in (ABS_X, ABS_Y):
            _ioctl(fd, UI_SET_ABSBIT, code)
            _ioctl(
                fd,
                UI_ABS_SETUP,
                struct.pack("HHiiiiii", code, 0, 0, 0, ABS_RANGE, 0, 0, 0),
            )
    name = f"DashHub virtual {kind}".encode()
    _ioctl(
        fd,
        UI_DEV_SETUP,
        struct.pack("HHHH80sI", 0x06, 0x1D6B, 0x0104 + len(_devices), 1, name, 0),
    )
    _ioctl(fd, UI_DEV_CREATE, 0)
    _devices[kind] = fd
    time.sleep(0.35)
    return fd


def _emit(fd, events):
    data = b"".join(EVENT.pack(0, 0, t, c, v) for t, c, v in events)
    os.write(fd, data + EVENT.pack(0, 0, EV_SYN, 0, 0))


class _Names(ctypes.Structure):
    _fields_ = [
        (k, ctypes.c_char_p) for k in ("rules", "model", "layout", "variant", "options")
    ]


def _layout_names():
    kxkb = Path.home() / ".config" / "kxkbrc"
    parser = configparser.RawConfigParser(strict=False)
    try:
        parser.read(kxkb, encoding="utf-8")
        if parser.get("Layout", "Use", fallback="false") == "true" and parser.get(
            "Layout", "LayoutList", fallback=""
        ):
            layout = parser.get("Layout", "LayoutList").split(",")[0]
            variant = parser.get("Layout", "VariantList", fallback="").split(",")[0]
            return layout, variant
    except (configparser.Error, OSError):
        pass
    if os.environ.get("XKB_DEFAULT_LAYOUT"):
        return os.environ["XKB_DEFAULT_LAYOUT"].split(",")[0], (
            os.environ.get("XKB_DEFAULT_VARIANT") or ""
        ).split(",")[0]
    try:
        status = run(["localectl", "status"])
        layout = re.search(r"X11 Layout:\s*(\S+)", status)
        variant = re.search(r"X11 Variant:\s*(\S+)", status)
        if layout:
            return layout.group(1).split(",")[0], variant.group(1).split(",")[
                0
            ] if variant else ""
    except Exception:
        pass
    return "us", ""


def _build_layout():
    table = {}
    path = ctypes.util.find_library("xkbcommon")
    if not path:
        return table
    xkb = ctypes.CDLL(path)
    xkb.xkb_context_new.restype = ctypes.c_void_p
    xkb.xkb_keymap_new_from_names.restype = ctypes.c_void_p
    xkb.xkb_keymap_new_from_names.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(_Names),
        ctypes.c_int,
    ]
    xkb.xkb_keymap_num_levels_for_key.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint32,
        ctypes.c_uint32,
    ]
    xkb.xkb_keymap_key_get_syms_by_level.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint32,
        ctypes.c_uint32,
        ctypes.c_uint32,
        ctypes.POINTER(ctypes.POINTER(ctypes.c_uint32)),
    ]
    xkb.xkb_keymap_key_get_mods_for_level.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint32,
        ctypes.c_uint32,
        ctypes.c_uint32,
        ctypes.POINTER(ctypes.c_uint32),
        ctypes.c_size_t,
    ]
    xkb.xkb_keymap_key_get_mods_for_level.restype = ctypes.c_size_t
    xkb.xkb_keymap_mod_get_index.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
    xkb.xkb_keysym_to_utf32.argtypes = [ctypes.c_uint32]
    xkb.xkb_keymap_unref.argtypes = [ctypes.c_void_p]
    xkb.xkb_context_unref.argtypes = [ctypes.c_void_p]
    layout, variant = _layout_names()
    context = xkb.xkb_context_new(0)
    names = _Names(b"evdev", b"pc105", layout.encode(), variant.encode(), None)
    keymap = xkb.xkb_keymap_new_from_names(context, ctypes.byref(names), 0)
    if not keymap:
        xkb.xkb_context_unref(context)
        return table
    shift = 1 << xkb.xkb_keymap_mod_get_index(keymap, b"Shift")
    level3 = 1 << xkb.xkb_keymap_mod_get_index(keymap, b"Mod5")
    try:
        for code in range(9, 256):
            if code - 8 >= 0x60:
                continue
            for level in range(xkb.xkb_keymap_num_levels_for_key(keymap, code, 0)):
                syms = ctypes.POINTER(ctypes.c_uint32)()
                if (
                    xkb.xkb_keymap_key_get_syms_by_level(
                        keymap, code, 0, level, ctypes.byref(syms)
                    )
                    != 1
                ):
                    continue
                char = xkb.xkb_keysym_to_utf32(syms[0])
                if not char:
                    continue
                masks = (ctypes.c_uint32 * 8)()
                count = xkb.xkb_keymap_key_get_mods_for_level(
                    keymap, code, 0, level, masks, 8
                )
                options = [m for m in masks[:count] if not m & ~(shift | level3)]
                if not options:
                    continue
                mask = min(options, key=lambda m: bin(m).count("1"))
                mods = ([SHIFT] if mask & shift else []) + (
                    [ALTGR] if mask & level3 else []
                )
                current = table.get(chr(char))
                if current is None or len(mods) < len(current[1]):
                    table[chr(char)] = (code - 8, mods)
    finally:
        xkb.xkb_keymap_unref(keymap)
        xkb.xkb_context_unref(context)
    return table


def layout():
    global _layout
    if _layout is None:
        try:
            _layout = _build_layout()
        except Exception:
            _layout = {}
    return _layout


def keycode(key):
    key = key.strip().lower()
    if key in KEY:
        return KEY[key]
    if key in DIGITS:
        return DIGITS[key]
    if key.startswith("numpad") and key[6:].isdigit() and int(key[6:]) < 10:
        return NUMPAD[int(key[6:])]
    if key.startswith("f") and key[1:].isdigit() and 1 <= int(key[1:]) <= 24:
        return FKEYS[int(key[1:]) - 1]
    if len(key) == 1:
        found = layout().get(key) or layout().get(key.upper())
        if found:
            return found[0]
        if key in QWERTY:
            return QWERTY[key]
    raise ValueError(f"unknown key: {key}")


def hotkey(combo):
    codes = [keycode(k) for k in combo.split("+") if k.strip()]
    with _lock:
        fd = _device("keyboard")
        for code in codes:
            _emit(fd, [(EV_KEY, code, 1)])
            time.sleep(0.01)
        time.sleep(0.03)
        for code in reversed(codes):
            _emit(fd, [(EV_KEY, code, 0)])
            time.sleep(0.01)


def _clipboard(text):
    commands = [
        [
            "busctl",
            "--user",
            "call",
            "org.kde.klipper",
            "/klipper",
            "org.kde.klipper.klipper",
            "setClipboardContents",
            "s",
            text,
        ]
    ]
    commands += [
        ["wl-copy", "--", text],
        ["xclip", "-selection", "clipboard"],
        ["xsel", "--clipboard", "--input"],
    ]
    for cmd in commands:
        if not which(cmd[0]):
            continue
        try:
            done = subprocess.run(
                cmd,
                input=None if text in cmd else text,
                text=True,
                env=clean_env(),
                capture_output=True,
                timeout=5,
            )
        except (OSError, subprocess.TimeoutExpired):
            continue
        if done.returncode == 0:
            return True
    return False


def type_text(text):
    table = layout()
    text = text.replace("\r\n", "\n")
    keys = []
    for char in text:
        if char == "\n":
            keys.append((KEY["enter"], []))
        elif char == "\t":
            keys.append((KEY["tab"], []))
        elif char in table:
            keys.append(table[char])
        else:
            keys = None
            break
    if keys is None:
        if not _clipboard(text):
            raise RuntimeError("some characters are not on the keyboard layout")
        time.sleep(0.1)
        return hotkey("ctrl+v")
    with _lock:
        fd = _device("keyboard")
        for code, mods in keys:
            for mod in mods:
                _emit(fd, [(EV_KEY, mod, 1)])
            _emit(fd, [(EV_KEY, code, 1)])
            _emit(fd, [(EV_KEY, code, 0)])
            for mod in reversed(mods):
                _emit(fd, [(EV_KEY, mod, 0)])
            time.sleep(0.004)


def click(button="left", double=False):
    code = BTN[button]
    with _lock:
        fd = _device("mouse")
        for _ in range(2 if double else 1):
            _emit(fd, [(EV_KEY, code, 1)])
            _emit(fd, [(EV_KEY, code, 0)])
            time.sleep(0.03)


def scroll(notches):
    with _lock:
        _emit(_device("mouse"), [(EV_REL, REL_WHEEL, int(notches))])


def _screen():
    tool = which("kscreen-doctor")
    if tool:
        try:
            data = json.loads(run([tool, "-j"]))
            right = bottom = 0
            for output in data.get("outputs", []):
                if not output.get("enabled"):
                    continue
                mode = next(
                    (
                        m
                        for m in output.get("modes", [])
                        if m.get("id") == output.get("currentModeId")
                    ),
                    None,
                )
                if not mode:
                    continue
                scale = float(output.get("scale") or 1)
                w, h = mode["size"]["width"], mode["size"]["height"]
                if output.get("rotation") in (2, 8):
                    w, h = h, w
                right = max(right, output["pos"]["x"] + w / scale)
                bottom = max(bottom, output["pos"]["y"] + h / scale)
            if right and bottom:
                return right, bottom
        except Exception:
            pass
    if which("xrandr"):
        try:
            m = re.search(r"current (\d+) x (\d+)", run(["xrandr", "--current"]))
            if m:
                return int(m.group(1)), int(m.group(2))
        except Exception:
            pass
    return 1920, 1080


def move(x, y, relative=False):
    with _lock:
        if relative:
            _emit(_device("mouse"), [(EV_REL, REL_X, int(x)), (EV_REL, REL_Y, int(y))])
            return
        width, height = _screen()
        ax = round(min(max(float(x) / max(width - 1, 1), 0), 1) * ABS_RANGE)
        ay = round(min(max(float(y) / max(height - 1, 1), 0), 1) * ABS_RANGE)
        _emit(_device("pointer"), [(EV_ABS, ABS_X, ax), (EV_ABS, ABS_Y, ay)])
