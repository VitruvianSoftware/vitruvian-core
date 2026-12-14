import asyncio
import sys
import time

GAP = 0.4
KINDS = ("keys", "click")
# Windows only reports the first five. Linux and macOS number the others, button6 to button16.
BUTTONS = ("left", "right", "middle", "back", "forward", *(f"button{n}" for n in range(6, 17)))
SYSTEM = "cmd" if sys.platform == "darwin" else "win"
MODIFIERS = {"ctrl": "ctrl", "control": "ctrl", "shift": "shift", "alt": "alt", "option": "alt",
             "win": SYSTEM, "cmd": SYSTEM, "command": SYSTEM, "super": SYSTEM, "meta": SYSTEM}


def Watch(emit, fail, mouse):
    if sys.platform == "win32":
        from .windows.input import Watch as native
    elif sys.platform == "darwin":
        from .macos.input import Watch as native
    else:
        from .linux.input import Watch as native
    return native(emit, fail, mouse)


def combo(trigger):
    keys = [k.strip().lower() for k in str(trigger.get("keys") or "").split("+") if k.strip()]
    held = frozenset(MODIFIERS[k] for k in keys if k in MODIFIERS)
    others = [k for k in keys if k not in MODIFIERS]
    if trigger.get("kind") == "click":
        return (held, "mouse:" + trigger["button"]) if trigger.get("button") in BUTTONS and not others else None
    return (held, others[0]) if len(others) == 1 else None


def times(trigger):
    try:
        return min(max(int(trigger.get("count") or 1), 1), 9)
    except (TypeError, ValueError):
        return 1


class Hotkeys:
    def __init__(self, launch, failed):
        self.launch, self.failed = launch, failed
        self.table, self.watch, self.mouse = {}, None, False
        self.streak, self.pending = {}, {}

    def sync(self, autos):
        table = {}
        for auto in autos:
            trigger = auto.get("trigger", {})
            press = combo(trigger) if auto.get("enabled", True) and trigger.get("kind") in KINDS else None
            if press:
                table.setdefault(press, []).append((times(trigger), auto))
        mouse = any(main.startswith("mouse:") for _, main in table)
        self.table = table
        if self.watch and (not table or mouse != self.mouse):
            self.stop()
        if table and not self.watch:
            loop, self.mouse = asyncio.get_running_loop(), mouse
            # The listener thread only hands over the presses an automation waits for. Everything else stops there.
            self.watch = Watch(lambda held, main: (held, main) in self.table and loop.call_soon_threadsafe(self.press, (held, main)),
                               lambda: loop.call_soon_threadsafe(self.failed), mouse)

    def stop(self):
        if self.watch:
            self.watch.stop()
        self.watch = None

    def press(self, key):
        now = time.monotonic()
        count, at = self.streak.get(key, (0, 0))
        count = count + 1 if now - at <= GAP else 1
        wanted = {n for n, _ in self.table.get(key, [])}
        timer = self.pending.pop(key, None)
        if timer:
            timer.cancel()
        if count >= max(wanted, default=0):
            self.streak.pop(key, None)
            self.fire(key, count)
        else:
            self.streak[key] = (count, now)
            if count in wanted:
                # A longer run of the same press exists, so wait to see whether this one goes on.
                self.pending[key] = asyncio.get_running_loop().call_later(GAP, self.fire, key, count)

    def fire(self, key, count):
        self.pending.pop(key, None)
        for n, auto in self.table.get(key, []):
            if n == count:
                self.launch(auto)
