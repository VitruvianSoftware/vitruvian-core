"""Read-only hardware telemetry, no sudo, private frameworks or external tools.

IORegistry properties are driver-dependent and are not a stable Apple API.
Known properties are also used by Stats (exelban/stats, Modules/GPU and
Modules/Bluetooth). Missing or invalid values are deliberately not invented.
"""
import math
import plistlib
import subprocess
import time

from ..xdg import clean_env


def registry(service):
    if service not in ("IOAccelerator", "AppleDeviceManagementHIDEventService"):
        raise ValueError("Unknown IORegistry service")
    try:
        result = subprocess.run(["/usr/sbin/ioreg", "-a", "-r", "-d", "1", "-c", service],
                                capture_output=True, timeout=3, check=True, env=clean_env())
        if len(result.stdout) > 4_000_000:
            return []
        rows = plistlib.loads(result.stdout)
        return rows if isinstance(rows, list) else []
    except (OSError, ValueError, plistlib.InvalidFileException, subprocess.SubprocessError):
        return []


def percent(value):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return None
    if not math.isfinite(value) or not 0 <= value <= 100:
        return None
    return round(value)


def text(value):
    if isinstance(value, bytes):
        return value.decode("utf-8", errors="replace").strip("\x00")
    return value if isinstance(value, str) else ""


def gpu_cards(rows):
    cards = []
    for row in rows:
        if not isinstance(row, dict):
            continue
        stats = row.get("PerformanceStatistics")
        if not isinstance(stats, dict):
            continue
        load = next((p for key in ("Device Utilization %", "GPU Activity(%)")
                     if (p := percent(stats.get(key))) is not None), None)
        if load is None:
            continue
        name = text(row.get("model")) or text(row.get("IOName")) or text(row.get("IOClass")) or "GPU"
        card = {"name": name, "gpu": load}
        # In use system memory is shared/system allocation, not dedicated VRAM.
        memory = stats.get("In use system memory")
        if isinstance(memory, int) and not isinstance(memory, bool) and memory >= 0:
            card["gpu_shared_used"] = round(memory / (2 ** 30), 2)
        cards.append(card)
    return cards


class MacGpus:
    def __init__(self):
        self.last = []
        self.checked = -1e20

    def read(self):
        now = time.monotonic()
        if now - self.checked >= 2:
            self.last = gpu_cards(registry("IOAccelerator"))
            self.checked = now
        return self.last


def bluetooth_batteries(rows):
    found = {}
    for row in rows:
        if not isinstance(row, dict) or row.get("BluetoothDevice") is not True:
            continue
        name = text(row.get("Product")).strip()
        level = percent(row.get("BatteryPercent"))
        if not name or level is None:
            continue
        # Do not publish serial numbers, addresses or unrelated registry data.
        found.setdefault(name, {"name": name, "level": level,
                               "charging": row.get("BatteryIsCharging") is True,
                               "source": "Bluetooth"})
    return list(found.values())


def bluetooth():
    return bluetooth_batteries(registry("AppleDeviceManagementHIDEventService"))


def controller_batteries(controllers, charging_states):
    """The GameController framework reports -1 for an unknown battery level."""
    out = []
    counts = {}
    for controller in controllers:
        try:
            battery = controller.battery()
            if battery is None:
                continue
            raw = battery.batteryLevel()
            level = percent(raw * 100)
            if level is None:
                continue
            name = text(controller.vendorName()).strip() or "Controller"
            counts[name] = counts.get(name, 0) + 1
            label = name if counts[name] == 1 else f"{name} {counts[name]}"
            out.append({"name": label, "level": level, "charging": battery.batteryState() in charging_states,
                        "source": "GameController", "kind": "gamepad"})
        except (AttributeError, TypeError, ValueError):
            continue
    return out


def controllers():
    import objc
    from GameController import GCController, GCDeviceBatteryStateCharging
    with objc.autorelease_pool():
        return controller_batteries(GCController.controllers(), {GCDeviceBatteryStateCharging})
