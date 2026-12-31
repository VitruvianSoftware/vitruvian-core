# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

"""Unit tests for DashHub macOS sleep/wake power watcher and _on_power cast handling."""

import asyncio
import ctypes
import importlib.util
from pathlib import Path
import sys
import threading
import types
import unittest
from unittest import mock

_SERVER_DIR = Path(__file__).resolve().parent.parent / "upstream" / "server"
_DASHHUB_DIR = _SERVER_DIR / "dashhub"


def _load_power_module():
    spec = importlib.util.spec_from_file_location(
        "dashhub_test_power", _DASHHUB_DIR / "power.py"
    )
    mod = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(mod)
    return mod


def _load_web_on_power():
    """Import the real dashhub.web._on_power with stdlib stubs for optional runtime deps."""

    class _RouteTableDef:
        def _reg(self, *_args, **_kwargs):
            return lambda fn: fn

        get = post = put = patch = delete = route = _reg

    aiohttp_web = types.ModuleType("aiohttp.web")
    aiohttp_web.AppKey = lambda *_args, **_kw: object()
    aiohttp_web.RouteTableDef = _RouteTableDef
    aiohttp_web.middleware = lambda fn: fn
    aiohttp_mod = types.ModuleType("aiohttp")
    aiohttp_mod.web = aiohttp_web
    aiohttp_mod.ClientTimeout = lambda **kw: kw
    aiohttp_mod.ClientSession = object
    aiohttp_mod.ClientError = Exception
    aiohttp_mod.WSMsgType = object

    psutil_mod = types.ModuleType("psutil")
    yarl_mod = types.ModuleType("yarl")
    yarl_mod.URL = str

    quickjs_mod = types.ModuleType("quickjs")
    objc_mod = types.ModuleType("objc")
    appkit_mod = types.ModuleType("AppKit")
    appkit_mod.NSWorkspace = object
    appkit_mod.NSBitmapImageRep = object
    appkit_mod.NSPNGFileType = 0
    quartz_mod = types.ModuleType("Quartz")
    quartz_mod.kCGEventFlagMaskControl = 0x40000
    quartz_mod.kCGEventFlagMaskShift = 0x20000
    quartz_mod.kCGEventFlagMaskAlternate = 0x80000
    quartz_mod.kCGEventFlagMaskCommand = 0x100000
    quartz_mod.kCGEventLeftMouseUp = 2
    quartz_mod.kCGEventRightMouseUp = 4
    quartz_mod.kCGEventOtherMouseUp = 26
    quartz_mod.kCGScrollEventUnitLine = 0
    quartz_mod.kCGMouseEventClickState = 1
    quartz_mod.kCGEventMouseMoved = 5
    quartz_mod.kCGMouseButtonLeft = 0
    appservices_mod = types.ModuleType("ApplicationServices")
    appservices_mod.AXIsProcessTrusted = lambda: False

    pychromecast_mod = types.ModuleType("pychromecast")
    pychromecast_config = types.ModuleType("pychromecast.config")
    pychromecast_config.APP_BACKDROP = "E8C28D3C"
    pychromecast_controllers = types.ModuleType("pychromecast.controllers")
    pychromecast_dashcast = types.ModuleType("pychromecast.controllers.dashcast")
    pychromecast_dashcast.DashCastController = object
    pychromecast_discovery = types.ModuleType("pychromecast.discovery")
    pychromecast_discovery.discover_chromecasts = lambda timeout=5: ([], None)

    pil_mod = types.ModuleType("PIL")
    pil_mod.UnidentifiedImageError = Exception
    pil_submods = {}
    for attr in (
        "Image",
        "ImageChops",
        "ImageColor",
        "ImageDraw",
        "ImageEnhance",
        "ImageFilter",
        "ImageFont",
        "ImageOps",
        "ImageGrab",
    ):
        sub = types.ModuleType(f"PIL.{attr}")
        setattr(pil_mod, attr, sub)
        pil_submods[f"PIL.{attr}"] = sub

    sd_mod = types.ModuleType("StreamDeck")
    sd_dev_mgr = types.ModuleType("StreamDeck.DeviceManager")
    sd_dev_mgr.DeviceManager = object
    sd_devs = types.ModuleType("StreamDeck.Devices")
    sd_dev_base = types.ModuleType("StreamDeck.Devices.StreamDeck")
    sd_dev_base.DialEventType = object
    sd_dev_base.TouchscreenEventType = object
    sd_img_helpers = types.ModuleType("StreamDeck.ImageHelpers")
    sd_img_helpers.PILHelper = object
    sd_transport_pkg = types.ModuleType("StreamDeck.Transport")
    sd_transport = types.ModuleType("StreamDeck.Transport.Transport")

    class _TransportStub:
        class Device:
            pass

    sd_transport.Transport = _TransportStub
    sd_transport.TransportError = Exception

    stubs = {
        "aiohttp": aiohttp_mod,
        "aiohttp.web": aiohttp_web,
        "psutil": psutil_mod,
        "yarl": yarl_mod,
        "quickjs": quickjs_mod,
        "objc": objc_mod,
        "AppKit": appkit_mod,
        "Quartz": quartz_mod,
        "ApplicationServices": appservices_mod,
        "pychromecast": pychromecast_mod,
        "pychromecast.config": pychromecast_config,
        "pychromecast.controllers": pychromecast_controllers,
        "pychromecast.controllers.dashcast": pychromecast_dashcast,
        "pychromecast.discovery": pychromecast_discovery,
        "PIL": pil_mod,
        **pil_submods,
        "StreamDeck": sd_mod,
        "StreamDeck.DeviceManager": sd_dev_mgr,
        "StreamDeck.Devices": sd_devs,
        "StreamDeck.Devices.StreamDeck": sd_dev_base,
        "StreamDeck.ImageHelpers": sd_img_helpers,
        "StreamDeck.Transport": sd_transport_pkg,
        "StreamDeck.Transport.Transport": sd_transport,
    }
    for mod_name in (
        "StreamDeckMini",
        "StreamDeckNeo",
        "StreamDeckOriginalV2",
        "StreamDeckPlus",
        "StreamDeckPlusXL",
        "StreamDeckXL",
    ):
        sub = types.ModuleType(f"StreamDeck.Devices.{mod_name}")
        setattr(sub, mod_name, object)
        stubs[f"StreamDeck.Devices.{mod_name}"] = sub
    saved = {name: sys.modules.get(name) for name in stubs}
    inserted_path = False
    try:
        sys.modules.update(stubs)
        if str(_SERVER_DIR) not in sys.path:
            sys.path.insert(0, str(_SERVER_DIR))
            inserted_path = True
        import dashhub.web as dashhub_web

        return dashhub_web._on_power
    finally:
        if inserted_path:
            sys.path.remove(str(_SERVER_DIR))
        for name, orig in saved.items():
            if orig is None:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = orig


class _FakeKeeper:
    def __init__(self):
        self.wake = threading.Event()


class _FakeHost:
    def __init__(self, queue):
        self.queue = queue

    def publish(self, event, data, ips=None):
        del ips
        self.queue.put_nowait((event, data))


class PowerWatchTest(unittest.TestCase):
    def setUp(self):
        self.power = _load_power_module()
        self.power._listener = None

    def test_darwin_can_system_sleep_acknowledges_without_emitting(self):
        events = []
        acks = []
        self.power._listener = events.append

        self.power._darwin_handle_message(
            self.power.K_IO_MESSAGE_CAN_SYSTEM_SLEEP,
            0x1234,
            77,
            lambda port, arg: acks.append((port, arg)),
        )

        self.assertEqual(events, [])
        self.assertEqual(acks, [(77, 0x1234)])

    def test_darwin_will_sleep_emits_sleep_before_ack(self):
        trace = []
        self.power._listener = lambda ev: trace.append(("emit", ev))

        self.power._darwin_handle_message(
            self.power.K_IO_MESSAGE_SYSTEM_WILL_SLEEP,
            0x5678,
            88,
            lambda port, arg: trace.append(("ack", port, arg)),
        )

        self.assertEqual(trace, [("emit", "sleep"), ("ack", 88, 0x5678)])

    def test_darwin_will_sleep_acknowledges_even_if_emit_raises(self):
        acks = []
        with mock.patch.object(self.power, "_emit", side_effect=RuntimeError("boom")):
            with self.assertRaises(RuntimeError):
                self.power._darwin_handle_message(
                    self.power.K_IO_MESSAGE_SYSTEM_WILL_SLEEP,
                    0x9ABC,
                    99,
                    lambda port, arg: acks.append((port, arg)),
                )

        self.assertEqual(acks, [(99, 0x9ABC)])

    def test_darwin_will_power_on_will_not_sleep_and_unknown_ignored(self):
        events = []
        acks = []
        self.power._listener = events.append
        allow = lambda port, arg: acks.append((port, arg))

        for msg in (
            self.power.K_IO_MESSAGE_SYSTEM_WILL_POWER_ON,
            self.power.K_IO_MESSAGE_SYSTEM_WILL_NOT_SLEEP,
            0xDEADBEEF,
        ):
            self.power._darwin_handle_message(msg, 0x11, 55, allow)

        self.assertEqual(events, [])
        self.assertEqual(acks, [])

    def test_darwin_has_powered_on_emits_wake_without_ack(self):
        events = []
        acks = []
        self.power._listener = events.append

        self.power._darwin_handle_message(
            self.power.K_IO_MESSAGE_SYSTEM_HAS_POWERED_ON,
            0,
            77,
            lambda port, arg: acks.append((port, arg)),
        )

        self.assertEqual(events, ["wake"])
        self.assertEqual(acks, [])

    def test_watch_darwin_starts_single_daemon_thread_and_swaps_listener(self):
        started = []

        class _FakeThread:
            def __init__(self, target, daemon=False, name=""):
                self.target = target
                self.daemon = daemon
                self.name = name

            def start(self):
                started.append((self.target, self.daemon, self.name))

        first_events = []
        second_events = []
        with (
            mock.patch.object(self.power.sys, "platform", "darwin"),
            mock.patch.object(self.power.threading, "Thread", _FakeThread),
        ):
            self.power.watch(first_events.append)
            self.power.watch(second_events.append)

        self.assertEqual(len(started), 1)
        self.assertEqual(started[0], (self.power._darwin_pump, True, "power"))

        self.power._emit("wake")
        self.assertEqual(first_events, [])
        self.assertEqual(second_events, ["wake"])

    def test_darwin_pump_lifecycle_callback_and_teardown_order(self):
        events = []
        self.power._listener = events.append
        calls = []
        callback_type = ctypes.CFUNCTYPE(
            None,
            ctypes.c_void_p,
            ctypes.c_uint32,
            ctypes.c_uint32,
            ctypes.c_void_p,
        )
        registered = {}

        class _FakeIOKit:
            def IORegisterForSystemPower(self, _refcon, port_ptr, cb, notifier_ptr):
                calls.append("IORegisterForSystemPower")
                registered["cb"] = cb
                port_ptr._obj.value = 0x1001
                notifier_ptr._obj.value = 0x2002
                return 0x3003

            def IONotificationPortGetRunLoopSource(self, port):
                calls.append(("IONotificationPortGetRunLoopSource", port.value))
                return 0x4004

            def IOAllowPowerChange(self, root_port, arg):
                calls.append(("IOAllowPowerChange", root_port, arg))
                return 0

            def IODeregisterForSystemPower(self, notifier_ptr):
                calls.append(("IODeregisterForSystemPower", notifier_ptr._obj.value))
                return 0

            def IONotificationPortDestroy(self, port):
                calls.append(("IONotificationPortDestroy", port.value))

            def IOServiceClose(self, root_port):
                calls.append(("IOServiceClose", root_port))
                return 0

        class _FakeCF:
            def CFRunLoopGetCurrent(self):
                calls.append("CFRunLoopGetCurrent")
                return 0x5005

            def CFRunLoopAddSource(self, rl, src, mode):
                calls.append(("CFRunLoopAddSource", rl, src, mode))

            def CFRunLoopRun(self):
                calls.append("CFRunLoopRun")
                cb = registered["cb"]
                cb(None, 0, self.power_mod.K_IO_MESSAGE_CAN_SYSTEM_SLEEP, 101)
                cb(None, 0, self.power_mod.K_IO_MESSAGE_SYSTEM_WILL_SLEEP, 202)
                cb(None, 0, self.power_mod.K_IO_MESSAGE_SYSTEM_WILL_POWER_ON, 0)
                cb(None, 0, self.power_mod.K_IO_MESSAGE_SYSTEM_HAS_POWERED_ON, 0)

            def CFRunLoopRemoveSource(self, rl, src, mode):
                calls.append(("CFRunLoopRemoveSource", rl, src, mode))

        fake_cf = _FakeCF()
        fake_cf.power_mod = self.power

        with mock.patch.object(
            self.power,
            "_load_darwin_frameworks",
            return_value=(
                _FakeIOKit(),
                fake_cf,
                callback_type,
                "kCFRunLoopDefaultMode",
            ),
        ):
            self.power._darwin_pump()

        self.assertEqual(events, ["sleep", "wake"])
        self.assertEqual(
            calls,
            [
                "IORegisterForSystemPower",
                ("IONotificationPortGetRunLoopSource", 0x1001),
                "CFRunLoopGetCurrent",
                ("CFRunLoopAddSource", 0x5005, 0x4004, "kCFRunLoopDefaultMode"),
                "CFRunLoopRun",
                ("IOAllowPowerChange", 0x3003, 101),
                ("IOAllowPowerChange", 0x3003, 202),
                ("CFRunLoopRemoveSource", 0x5005, 0x4004, "kCFRunLoopDefaultMode"),
                ("IODeregisterForSystemPower", 0x2002),
                ("IONotificationPortDestroy", 0x1001),
                ("IOServiceClose", 0x3003),
            ],
        )

    def test_darwin_pump_handles_framework_load_and_register_failure(self):
        with mock.patch.object(
            self.power, "_load_darwin_frameworks", side_effect=OSError("no iokit")
        ):
            self.power._darwin_pump()

        callback_type = ctypes.CFUNCTYPE(
            None, ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32, ctypes.c_void_p
        )

        class _FailingIOKit:
            def IORegisterForSystemPower(self, *_args):
                return 0

        with mock.patch.object(
            self.power,
            "_load_darwin_frameworks",
            return_value=(_FailingIOKit(), object(), callback_type, "mode"),
        ):
            self.power._darwin_pump()

    def test_web_on_power_sleep_and_wake_transitions(self):
        on_power = _load_web_on_power()
        loop = asyncio.new_event_loop()
        loop_ready = threading.Event()
        queue_holder = {}

        def _run_loop():
            asyncio.set_event_loop(loop)
            queue_holder["q"] = asyncio.Queue()
            loop_ready.set()
            loop.run_forever()

        loop_thread = threading.Thread(target=_run_loop, daemon=True)
        loop_thread.start()
        self.assertTrue(loop_ready.wait(2), "event loop did not start")

        try:
            keeper_a = _FakeKeeper()
            keeper_b = _FakeKeeper()
            app = {
                "host": _FakeHost(queue_holder["q"]),
                "casts": {"192.168.1.10": keeper_a, "192.168.1.11": keeper_b},
            }
            self.power._listener = lambda ev: on_power(app, loop, ev)
            acks = []
            allow = lambda port, arg: acks.append((port, arg))

            # 1. Idle sleep check acknowledges without notifying screens or waking casts.
            self.power._darwin_handle_message(
                self.power.K_IO_MESSAGE_CAN_SYSTEM_SLEEP, 11, 7, allow
            )
            self.assertEqual(acks, [(7, 11)])
            self.assertFalse(keeper_a.wake.is_set())
            self.assertFalse(keeper_b.wake.is_set())

            # 2. System will sleep publishes SSE power sleep event and acknowledges.
            self.power._darwin_handle_message(
                self.power.K_IO_MESSAGE_SYSTEM_WILL_SLEEP, 22, 7, allow
            )
            self.assertEqual(acks, [(7, 11), (7, 22)])
            fut = asyncio.run_coroutine_threadsafe(
                asyncio.wait_for(queue_holder["q"].get(), timeout=2.0), loop
            )
            self.assertEqual(fut.result(timeout=2.0), ("power", {"state": "sleep"}))
            self.assertFalse(keeper_a.wake.is_set())
            self.assertFalse(keeper_b.wake.is_set())

            # 3. Early power-on does not wake CastKeepers prematurely.
            self.power._darwin_handle_message(
                self.power.K_IO_MESSAGE_SYSTEM_WILL_POWER_ON, 0, 7, allow
            )
            self.assertFalse(keeper_a.wake.is_set())
            self.assertFalse(keeper_b.wake.is_set())

            # 4. System has powered on wakes all CastKeepers without publishing sleep.
            self.power._darwin_handle_message(
                self.power.K_IO_MESSAGE_SYSTEM_HAS_POWERED_ON, 0, 7, allow
            )
            self.assertTrue(keeper_a.wake.wait(timeout=2.0))
            self.assertTrue(keeper_b.wake.wait(timeout=2.0))
            self.assertTrue(queue_holder["q"].empty())
        finally:
            loop.call_soon_threadsafe(loop.stop)
            loop_thread.join(timeout=2.0)
            loop.close()

    @unittest.skipUnless(sys.platform == "darwin", "macOS IOKit smoke test")
    def test_darwin_live_iokit_registration_and_teardown(self):
        # Verify macOS IOKit + CoreFoundation load with valid symbols and clean teardown.
        iokit, cf, _cb_type, default_mode = self.power._load_darwin_frameworks()
        self.assertIsNotNone(iokit)
        self.assertIsNotNone(cf)
        self.assertTrue(bool(default_mode.value))

        stop_event = threading.Event()
        ready_event = threading.Event()
        t = threading.Thread(
            target=self.power._darwin_pump,
            kwargs={"stop_event": stop_event, "ready_event": ready_event},
            daemon=True,
        )
        t.start()
        registered = ready_event.wait(timeout=2.0)
        stop_event.set()
        t.join(timeout=3.0)
        self.assertFalse(t.is_alive(), "darwin power pump thread did not exit cleanly")
        self.assertTrue(
            registered,
            "IORegisterForSystemPower did not register cleanly on macOS",
        )


if __name__ == "__main__":
    unittest.main()
