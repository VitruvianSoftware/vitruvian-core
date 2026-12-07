import asyncio
import ctypes
import glob
import os
import re
import sys
import time

import psutil

from .. import deck, focus
from ..api import Plugin, field, preset

METRICS = [["cpu", "core.cpu"], ["ram", "core.memory"], ["gpu", "core.gpu"], ["vram", "core.video_memory"],
           ["disk", "core.system_disk"], ["net", "core.network"], ["swap", "core.page_file"]]
if sys.platform == "darwin":
    METRICS = [metric for metric in METRICS if metric[0] != "vram"]
GB = 2 ** 30


def vram_sizes():
    base = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
    if sys.platform != "win32":
        return []
    import winreg

    sizes = []
    for i in range(8):
        try:
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, f"{base}\\{i:04d}") as key:
                sizes.append(winreg.QueryValueEx(key, "HardwareInformation.qwMemorySize")[0])
        except OSError:
            continue
    return sizes


LUID = re.compile(r"luid_0x[0-9a-f]+_0x([0-9a-f]+)", re.I)


def adapter(luid):
    if sys.platform != "win32":
        return None
    import winreg

    base = r"SOFTWARE\Microsoft\DirectX"
    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, base) as root:
            for i in range(winreg.QueryInfoKey(root)[0]):
                with winreg.OpenKey(root, winreg.EnumKey(root, i)) as key:
                    try:
                        if winreg.QueryValueEx(key, "AdapterLuid")[0] & 0xFFFFFFFF == luid:
                            return winreg.QueryValueEx(key, "Description")[0], winreg.QueryValueEx(key, "DedicatedVideoMemory")[0]
                    except OSError:
                        continue
    except OSError:
        pass
    return None


SYSTEM_DISK = os.environ.get("SystemDrive", "C:") + "\\" if sys.platform == "win32" else "/"
HIDDEN_FS = {"squashfs", "overlay", "tmpfs", "devtmpfs", "efivarfs", "vfat", "iso9660"}
HIDDEN_MOUNTS = ("/boot", "/efi", "/snap/", "/var/lib/snapd", "/var/lib/docker")


def slug(name):
    # ASCII only, because templates read {system.drive.d.percent} with a [\w.] pattern.
    return re.sub(r"\W+", "_", name, flags=re.ASCII).strip("_").lower() or "root"


def nics():
    up = {name for name, stat in psutil.net_if_stats().items() if stat.isup and "loopback" not in name.lower() and name != "lo"}
    return {name: c for name, c in psutil.net_io_counters(pernic=True).items() if name in up and (c.bytes_recv or c.bytes_sent)}


def disks():
    system = SYSTEM_DISK.rstrip("\\/").upper() or "/"
    out, seen = [], set()
    for part in psutil.disk_partitions(all=False):
        if {"cdrom", "remote"} & set(part.opts.split(",")):
            continue
        if sys.platform != "win32":
            if part.fstype in HIDDEN_FS or part.mountpoint.startswith(HIDDEN_MOUNTS) or part.device in seen:
                continue
            seen.add(part.device)
        try:
            use = psutil.disk_usage(part.mountpoint)
        except OSError:
            continue
        name = part.mountpoint.rstrip("\\/") or "/"
        out.append({"name": name, "percent": round(use.percent), "used": round(use.used / GB), "total": round(use.total / GB),
                    "system": name.upper() == system})
    return sorted(out, key=lambda d: not d["system"])


class _Util(ctypes.Structure):
    _fields_ = [("gpu", ctypes.c_uint), ("memory", ctypes.c_uint)]


class _Memory(ctypes.Structure):
    _fields_ = [("total", ctypes.c_ulonglong), ("free", ctypes.c_ulonglong), ("used", ctypes.c_ulonglong)]


class LinuxGpus:
    def __init__(self):
        self.nvml = None
        self.handles = []
        try:
            nvml = ctypes.CDLL("libnvidia-ml.so.1")
            if nvml.nvmlInit_v2() == 0:
                count = ctypes.c_uint()
                nvml.nvmlDeviceGetCount_v2(ctypes.byref(count))
                for i in range(count.value):
                    handle = ctypes.c_void_p()
                    if nvml.nvmlDeviceGetHandleByIndex_v2(i, ctypes.byref(handle)) == 0:
                        name = ctypes.create_string_buffer(96)
                        nvml.nvmlDeviceGetName(handle, name, 96)
                        self.handles.append((handle, name.value.decode(errors="replace")))
                self.nvml = nvml
        except OSError:
            pass
        self.amd = [os.path.dirname(p) for p in sorted(glob.glob("/sys/class/drm/card[0-9]*/device/gpu_busy_percent"))]

    def read(self):
        cards = []
        for handle, name in self.handles:
            util, mem = _Util(), _Memory()
            if self.nvml.nvmlDeviceGetUtilizationRates(handle, ctypes.byref(util)) or self.nvml.nvmlDeviceGetMemoryInfo(handle, ctypes.byref(mem)):
                continue
            cards.append((mem.total, {"name": name, "gpu": int(util.gpu), "vram_used": round(mem.used / GB, 1),
                                      "vram_total": round(mem.total / GB, 1), "vram": round(mem.used / mem.total * 100) if mem.total else 0}))
        for device in self.amd:
            try:
                busy = int(open(f"{device}/gpu_busy_percent").read())
                used = int(open(f"{device}/mem_info_vram_used").read())
                total = int(open(f"{device}/mem_info_vram_total").read())
            except (OSError, ValueError):
                continue
            card = {"name": "AMD GPU", "gpu": busy, "vram_used": round(used / GB, 1), "vram_total": round(total / GB, 1),
                    "vram": round(used / total * 100) if total else 0}
            cards.append((total, card))
        return [card for _, card in sorted(cards, key=lambda c: -c[0])]


class System(Plugin):
    id = "system"
    name = "core.hardware"
    icon = "cpu"
    description = "core.cpu_memory_graphics_card_disk_and"
    category = "windows"
    presets = [
        preset("core.cpu", "cpu", "gauge", w=4, h=2, label="core.cpu", path="system.cpu", max=100, unit="%"),
        preset("core.memory", "cpu", "gauge", w=4, h=2, label="core.memory", path="system.ram", max=100, unit="%"),
        preset("core.gpu", "monitor", "gauge", w=4, h=2, label="core.gpu", path="system.gpu", max=100, unit="%"),
        preset("core.video_memory", "monitor", "gauge", w=4, h=2, label="core.video_memory", path="system.vram", max=100, unit="%"),
        preset("core.cpu_graph", "sliders", "graph", w=4, h=2, label="core.cpu", path="system.cpu", max=100, unit="%"),
        preset("core.gpu_graph", "sliders", "graph", w=4, h=2, label="core.gpu", path="system.gpu", max=100, unit="%"),
        preset("core.uptime", "clock", "value", label="core.uptime", icon="clock", text="{system.uptime}"),
        preset("core.processes", "app", "value", label="core.processes", icon="app", text="{system.processes}"),
    ]
    if sys.platform == "darwin":
        presets = [p for p in presets if p["widget"].get("path") != "system.vram"]
    widgets = [dict(type="system.stats", label="core.pc_load", icon="cpu", w=4, h=2, fields=[
        field("metrics", "core.metrics_shown", kind="multi", choices=METRICS, default=["cpu", "ram", "disk"] if sys.platform == "darwin" else ["cpu", "ram", "vram"]),
    ])]

    @property
    def interval(self):
        return deck.checks(self.host.deck)["system"]

    async def start(self):
        self.launches = focus.LaunchWatch()
        self.front = {}
        self.gpu = None
        self.cards = {}
        self.sizes = vram_sizes()
        self.net = (time.time(), psutil.net_io_counters(), nics())
        self.speed = (0.0, 0.0)
        self.nic_speed = {}
        psutil.cpu_percent(None)
        try:
            import win32pdh

            self.pdh = win32pdh
            query = win32pdh.OpenQuery()
            self.gpu = (query,
                        win32pdh.AddEnglishCounter(query, r"\GPU Adapter Memory(*)\Dedicated Usage"),
                        win32pdh.AddEnglishCounter(query, r"\GPU Engine(*engtype_3D)\Utilization Percentage"))
            win32pdh.CollectQueryData(query)
        except Exception:
            self.gpu = None
        self.linux_gpu = LinuxGpus() if sys.platform.startswith("linux") else None
        self.mac_gpu = None
        if sys.platform == "darwin":
            from ..macos.hardware import MacGpus
            self.mac_gpu = MacGpus()
        loop, wake = asyncio.get_running_loop(), asyncio.Event()

        def woken():
            if not loop.is_closed():
                loop.call_soon_threadsafe(wake.set)

        self.watcher = asyncio.create_task(focus.watch(woken))
        self.follower = asyncio.create_task(self._follow(wake))

    def _since(self, seconds):
        hours, minutes = int(seconds // 3600), int(seconds % 3600 // 60)
        if hours >= 24:
            return self.t("core.days_d_hours_h", days=hours // 24, hours=hours % 24)
        return self.t("core.hours_h_minutes_02d_min", hours=hours, minutes=minutes)

    async def poll(self):
        mem = psutil.virtual_memory()
        now, counters, cards = time.time(), psutil.net_io_counters(), nics()
        then, old, old_cards = self.net
        if now - then >= 0.5:
            span = now - then

            def rate(new, before):
                return tuple(round(max(0, a - b) * 8 / span / 1e6, 1) for a, b in
                             ((new.bytes_recv, before.bytes_recv), (new.bytes_sent, before.bytes_sent)))

            self.speed = rate(counters, old)
            self.nic_speed = {name: rate(c, old_cards[name]) for name, c in cards.items() if name in old_cards}
            self.net = (now, counters, cards)
        drives = disks()
        out = {
            "cpu": round(psutil.cpu_percent(None)),
            "ram": round(mem.percent),
            "ram_used": round(mem.used / GB, 1),
            "ram_total": round(mem.total / GB, 1),
            "disk": round(psutil.disk_usage(SYSTEM_DISK).percent),
            "net_down": self.speed[0],
            "net_up": self.speed[1],
            "disks": drives,
            "drive": {slug(d["name"]): {k: d[k] for k in ("percent", "used", "total")} for d in drives},
            "nic": {slug(name): {"name": name, "down": down, "up": up} for name, (down, up) in self.nic_speed.items()},
            "swap": round(psutil.swap_memory().percent),
            "processes": len(psutil.pids()),
            "cores": psutil.cpu_count(),
            "uptime": self._since(now - psutil.boot_time()),
        }
        if self.gpu:
            try:
                query, mem_counter, load_counter = self.gpu
                self.pdh.CollectQueryData(query)
                used = {}
                for name, value in self.pdh.GetFormattedCounterArray(mem_counter, self.pdh.PDH_FMT_LARGE).items():
                    used[int(LUID.search(name).group(1), 16)] = value
                load = {}
                for name, value in self.pdh.GetFormattedCounterArray(load_counter, self.pdh.PDH_FMT_DOUBLE).items():
                    luid = int(LUID.search(name).group(1), 16)
                    load[luid] = load.get(luid, 0) + value
                cards = []
                for luid, bytes_used in used.items():
                    if luid not in self.cards:
                        name, total = adapter(luid) or ("GPU", 0)
                        self.cards[luid] = (name, next((v for v in sorted(self.sizes) if total <= v <= total * 1.1), total or max(self.sizes, default=0)))
                    name, total = self.cards[luid]
                    if name.startswith("Microsoft"):
                        continue
                    card = {"name": name, "gpu": round(min(load.get(luid, 0), 100)), "vram_used": round(bytes_used / GB, 1)}
                    if total:
                        card.update(vram_total=round(total / GB, 1), vram=round(bytes_used / total * 100))
                    cards.append((total, card))
                gpus = [card for _, card in sorted(cards, key=lambda c: -c[0])]
                if gpus:
                    out["gpus"] = gpus
                    out.update({k: v for k, v in gpus[0].items() if k != "name"})
            except Exception:
                pass
        if self.linux_gpu:
            try:
                gpus = await asyncio.to_thread(self.linux_gpu.read)
                if gpus:
                    out["gpus"] = gpus
                    out.update({k: v for k, v in gpus[0].items() if k != "name"})
            except Exception:
                pass
        if self.mac_gpu:
            try:
                gpus = await asyncio.to_thread(self.mac_gpu.read)
                if gpus:
                    out["gpus"] = gpus
                    out.update({k: v for k, v in gpus[0].items() if k != "name"})
            except Exception:
                pass
        if "gpus" in out:
            out["card"] = {str(i + 1): card for i, card in enumerate(out["gpus"])}
        profiles = self.host.deck.get("profiles") or []
        watched = {focus.app_name(app) for p in profiles if deck.profile_trigger(p) == "launch" for app in p["apps"]} - {""}
        running = await asyncio.to_thread(focus.running_names) if watched else set()
        out["profile_launches"] = self.launches.update(watched, running)
        return {**out, **self.front}

    async def stop(self):
        for task in (self.follower, self.watcher):
            task.cancel()

    async def _follow(self, wake):
        while True:
            profiles = self.host.deck.get("profiles") or []
            modes = {deck.profile_trigger(p) for p in profiles if p.get("apps")}
            modes |= {"fullscreen" for p in profiles if p.get("anyFullscreen")}
            if self.host.clients:
                front = await focus.foreground(fullscreen="fullscreen" in modes) if modes & {"foreground", "fullscreen"} else None
                found = {} if front is None else {"focus": front.app, **({} if front.fullscreen is None else {"fullscreen": front.fullscreen})}
                if found != self.front:
                    self.front = found
                    current = self.host.state.get("system")
                    if current is not None:
                        self.host.set_state("system", {**{k: v for k, v in current.items() if k not in ("focus", "fullscreen")}, **found})
            try:
                await asyncio.wait_for(wake.wait(), focus.poll_every(deck.checks(self.host.deck)["focus"]))
            except asyncio.TimeoutError:
                pass
            wake.clear()
