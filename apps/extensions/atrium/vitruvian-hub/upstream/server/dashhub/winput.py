import ctypes
import time
from ctypes import wintypes

user32 = ctypes.windll.user32

VK = {
    "ctrl": 0x11,
    "shift": 0x10,
    "alt": 0x12,
    "win": 0x5B,
    "enter": 0x0D,
    "esc": 0x1B,
    "space": 0x20,
    "tab": 0x09,
    "backspace": 0x08,
    "delete": 0x2E,
    "insert": 0x2D,
    "home": 0x24,
    "end": 0x23,
    "pageup": 0x21,
    "pagedown": 0x22,
    "up": 0x26,
    "down": 0x28,
    "left": 0x25,
    "right": 0x27,
    "printscreen": 0x2C,
    "pause": 0x13,
    "capslock": 0x14,
    "volumeup": 0xAF,
    "volumedown": 0xAE,
    "volumemute": 0xAD,
    "medianext": 0xB0,
    "mediaprev": 0xB1,
    "mediaplay": 0xB3,
    "mediastop": 0xB2,
}
EXTENDED = {0x2E, 0x2D, 0x24, 0x23, 0x21, 0x22, 0x26, 0x28, 0x25, 0x27, 0x5B}
KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE = 1, 2, 4
MOUSE = {
    "left": (0x0002, 0x0004),
    "right": (0x0008, 0x0010),
    "middle": (0x0020, 0x0040),
}
MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL = 0x0001, 0x0800


def vk(key):
    key = key.strip().lower()
    if key in VK:
        return VK[key]
    if len(key) == 1 and key.isalnum():
        return ord(key.upper())
    if key.startswith("numpad") and key[6:].isdigit():
        return 0x60 + int(key[6:])
    if key.startswith("f") and key[1:].isdigit() and 1 <= int(key[1:]) <= 24:
        return 0x6F + int(key[1:])
    raise ValueError(f"unknown key: {key}")


def hotkey(combo):
    codes = [vk(k) for k in combo.split("+") if k.strip()]
    for up in (False, True):
        for code in reversed(codes) if up else codes:
            flags = (KEYEVENTF_KEYUP if up else 0) | (
                KEYEVENTF_EXTENDEDKEY if code in EXTENDED else 0
            )
            user32.keybd_event(code, user32.MapVirtualKeyW(code, 0), flags, 0)
        time.sleep(0.05)


class _KEYBDINPUT(ctypes.Structure):
    _fields_ = [
        ("wVk", wintypes.WORD),
        ("wScan", wintypes.WORD),
        ("dwFlags", wintypes.DWORD),
        ("time", wintypes.DWORD),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class _INPUT(ctypes.Structure):
    class _U(ctypes.Union):
        _fields_ = [("ki", _KEYBDINPUT), ("pad", ctypes.c_byte * 32)]

    _fields_ = [("type", wintypes.DWORD), ("u", _U)]


def type_text(text):
    units = text.encode("utf-16-le")
    events = []
    for i in range(0, len(units), 2):
        code = int.from_bytes(units[i : i + 2], "little")
        for flags in (KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP):
            inp = _INPUT(type=1)
            inp.u.ki = _KEYBDINPUT(0, code, flags, 0, 0)
            events.append(inp)
    if events:
        user32.SendInput(
            len(events), (_INPUT * len(events))(*events), ctypes.sizeof(_INPUT)
        )


def click(button="left", double=False):
    down, up = MOUSE[button]
    for _ in range(2 if double else 1):
        user32.mouse_event(down, 0, 0, 0, 0)
        user32.mouse_event(up, 0, 0, 0, 0)


def scroll(notches):
    user32.mouse_event(MOUSEEVENTF_WHEEL, 0, 0, int(notches) * 120, 0)


def move(x, y, relative=False):
    if relative:
        user32.mouse_event(MOUSEEVENTF_MOVE, int(x), int(y), 0, 0)
    else:
        user32.SetCursorPos(int(x), int(y))
