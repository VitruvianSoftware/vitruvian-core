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

"""Unit tests for DashHub macOS CoreAudio volume_state() via upstream coreaudio.py."""

import importlib.util
from pathlib import Path
import struct
import sys
import types
import unittest
from unittest import mock

_DASHHUB_DIR = (
    Path(__file__).resolve().parent.parent / "upstream" / "server" / "dashhub"
)


def _fourcc(code):
    return struct.unpack(">I", code.encode("ascii"))[0]


def _load_modules():
    stub_names = (
        "psutil",
        "objc",
        "aiohttp",
        "AppKit",
        "dashhub",
        "dashhub.xdg",
        "dashhub.api",
        "dashhub.appwatch",
        "dashhub.capture",
        "dashhub.macos",
        "dashhub.macos.coreaudio",
        "dashhub.macos.input",
    )
    saved = {name: sys.modules.get(name) for name in stub_names}

    psutil_mod = types.ModuleType("psutil")
    objc_mod = types.ModuleType("objc")
    aiohttp_mod = types.ModuleType("aiohttp")
    aiohttp_web_mod = types.ModuleType("aiohttp.web")
    aiohttp_web_mod.json_response = lambda *a, **kw: None
    aiohttp_mod.web = aiohttp_web_mod
    appkit_mod = types.ModuleType("AppKit")
    appkit_mod.NSWorkspace = object
    appkit_mod.NSBitmapImageRep = object
    appkit_mod.NSPNGFileType = 0

    dashhub_pkg = types.ModuleType("dashhub")
    dashhub_pkg.__path__ = [str(_DASHHUB_DIR)]
    xdg_mod = types.ModuleType("dashhub.xdg")
    xdg_mod.clean_env = lambda: {}
    api_mod = types.ModuleType("dashhub.api")

    class _Plugin:
        pass

    api_mod.Plugin = _Plugin
    api_mod.action = lambda *_a, **_kw: lambda fn: fn
    api_mod.button = lambda *_a, **_kw: {}
    api_mod.control = lambda *_a, **_kw: lambda fn: fn
    api_mod.field = lambda *_a, **_kw: {}
    api_mod.slider = lambda *_a, **_kw: {}
    appwatch_mod = types.ModuleType("dashhub.appwatch")
    appwatch_mod.AppWatch = object

    class _Capture:
        pass

    capture_mod = types.ModuleType("dashhub.capture")
    capture_mod.Capture = _Capture
    macos_pkg = types.ModuleType("dashhub.macos")
    macos_pkg.__path__ = [str(_DASHHUB_DIR / "macos")]
    input_mod = types.ModuleType("dashhub.macos.input")

    sys.modules["psutil"] = psutil_mod
    sys.modules["objc"] = objc_mod
    sys.modules["aiohttp"] = aiohttp_mod
    sys.modules["AppKit"] = appkit_mod
    sys.modules["dashhub"] = dashhub_pkg
    sys.modules["dashhub.xdg"] = xdg_mod
    sys.modules["dashhub.api"] = api_mod
    sys.modules["dashhub.appwatch"] = appwatch_mod
    sys.modules["dashhub.capture"] = capture_mod
    sys.modules["dashhub.macos"] = macos_pkg
    sys.modules["dashhub.macos.input"] = input_mod

    try:
        ca_spec = importlib.util.spec_from_file_location(
            "dashhub.macos.coreaudio", _DASHHUB_DIR / "macos" / "coreaudio.py"
        )
        ca_mod = importlib.util.module_from_spec(ca_spec)
        assert ca_spec.loader is not None
        ca_spec.loader.exec_module(ca_mod)
        sys.modules["dashhub.macos.coreaudio"] = ca_mod

        spec = importlib.util.spec_from_file_location(
            "dashhub.macos.builtin", _DASHHUB_DIR / "macos" / "builtin.py"
        )
        mod = importlib.util.module_from_spec(spec)
        assert spec.loader is not None
        spec.loader.exec_module(mod)
        return ca_mod, mod
    finally:
        for name, orig in saved.items():
            if orig is None:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = orig


class _FakeHAL:
    _GLOBAL = int.from_bytes(b"glob", "big")

    def __init__(self, u32s=None, f32s=None, present=None):
        self.u32s = u32s or {}
        self.f32s = f32s or {}
        self.present = present or set()

    def u32(self, obj, selector, scope=_GLOBAL, element=0):
        return self.u32s.get((obj, selector, scope, element))

    def f32(self, obj, selector, scope=_GLOBAL, element=0):
        return self.f32s.get((obj, selector, scope, element))

    def has(self, obj, selector, scope=_GLOBAL, element=0):
        return (obj, selector, scope, element) in self.present


class MacOSVolumeTest(unittest.TestCase):
    def setUp(self):
        self.coreaudio, self.mod = _load_modules()

    def test_volume_state_reads_coreaudio_without_osascript(self):
        ca = self.coreaudio
        fake = _FakeHAL(
            u32s={
                (ca.SYSTEM, ca.DEFAULT_OUTPUT, ca.GLOBAL, ca.MAIN): 85,
                (ca.SYSTEM, ca.DEFAULT_INPUT, ca.GLOBAL, ca.MAIN): 97,
                (85, ca.MUTE, ca.OUTPUT, ca.MAIN): 0,
            },
            f32s={
                (85, ca.VIRTUAL_MAIN, ca.OUTPUT, ca.MAIN): 0.3,
                (97, ca.VOLUME, ca.INPUT, 1): 0.94,
            },
            present={(85, ca.MUTE, ca.OUTPUT, ca.MAIN)},
        )
        with (
            mock.patch.object(self.coreaudio, "hal", return_value=fake),
            mock.patch.object(
                self.mod,
                "_script",
                side_effect=AssertionError("osascript must not run"),
            ),
        ):
            self.assertEqual(self.mod.volume_state(), (0.3, False, 0.94))

    def test_volume_state_falls_back_to_volm_and_defaults_muted_false(self):
        ca = self.coreaudio
        fake = _FakeHAL(
            u32s={
                (ca.SYSTEM, ca.DEFAULT_OUTPUT, ca.GLOBAL, ca.MAIN): 42,
            },
            f32s={
                (42, ca.VOLUME, ca.OUTPUT, 1): 0.72,
            },
        )
        with (
            mock.patch.object(self.coreaudio, "hal", return_value=fake),
            mock.patch.object(
                self.mod,
                "_script",
                side_effect=AssertionError("osascript must not run"),
            ),
        ):
            self.assertEqual(self.mod.volume_state(), (0.72, False, None))

    def test_volume_state_no_devices_skips_osascript(self):
        fake = _FakeHAL()
        with (
            mock.patch.object(self.coreaudio, "hal", return_value=fake),
            mock.patch.object(
                self.mod,
                "_script",
                side_effect=AssertionError("osascript must not run"),
            ),
        ):
            self.assertEqual(self.mod.volume_state(), (None, None, None))

    def test_volume_state_falls_back_to_osascript_when_coreaudio_unavailable(self):
        with (
            mock.patch.object(self.coreaudio, "hal", return_value=None),
            mock.patch.object(
                self.mod, "_script", return_value="45|true|missing value"
            ),
        ):
            self.assertEqual(self.mod.volume_state(force=True), (0.45, True, None))

    @unittest.skipUnless(sys.platform == "darwin", "CoreAudio framework is macOS-only")
    def test_live_darwin_coreaudio_returns_valid_tuple(self):
        res = self.coreaudio.read_state(
            self.coreaudio.SlowReading(lambda: (None, None, None))
        )
        self.assertIsNotNone(res)
        level, muted, mic = res
        if level is not None:
            self.assertTrue(0.0 <= level <= 1.0)
        if muted is not None:
            self.assertIsInstance(muted, bool)
        if mic is not None:
            self.assertTrue(0.0 <= mic <= 1.0)


if __name__ == "__main__":
    unittest.main()
