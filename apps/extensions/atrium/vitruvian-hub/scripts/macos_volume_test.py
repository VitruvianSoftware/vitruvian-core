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

"""Unit tests for DashHub macOS CoreAudio volume_state() replacement."""

import ctypes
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


def _load_builtin_module():
    stub_names = (
        "psutil",
        "objc",
        "AppKit",
        "dashhub",
        "dashhub.xdg",
        "dashhub.api",
        "dashhub.appwatch",
        "dashhub.macos",
        "dashhub.macos.input",
    )
    saved = {name: sys.modules.get(name) for name in stub_names}

    psutil_mod = types.ModuleType("psutil")
    objc_mod = types.ModuleType("objc")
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
    macos_pkg = types.ModuleType("dashhub.macos")
    macos_pkg.__path__ = [str(_DASHHUB_DIR / "macos")]
    input_mod = types.ModuleType("dashhub.macos.input")

    sys.modules["psutil"] = psutil_mod
    sys.modules["objc"] = objc_mod
    sys.modules["AppKit"] = appkit_mod
    sys.modules["dashhub"] = dashhub_pkg
    sys.modules["dashhub.xdg"] = xdg_mod
    sys.modules["dashhub.api"] = api_mod
    sys.modules["dashhub.appwatch"] = appwatch_mod
    sys.modules["dashhub.macos"] = macos_pkg
    sys.modules["dashhub.macos.input"] = input_mod

    try:
        spec = importlib.util.spec_from_file_location(
            "dashhub.macos.builtin", _DASHHUB_DIR / "macos" / "builtin.py"
        )
        mod = importlib.util.module_from_spec(spec)
        assert spec.loader is not None
        spec.loader.exec_module(mod)
        return mod
    finally:
        for name, orig in saved.items():
            if orig is None:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = orig


class _FakeCoreAudio:
    def __init__(self, properties):
        self.properties = properties

    def _unpack_addr(self, addr_ptr):
        addr = ctypes.cast(addr_ptr, ctypes.POINTER(self.addr_type)).contents
        return (addr.mSelector, addr.mScope, addr.mElement)

    def AudioObjectHasProperty(self, obj, addr_ptr):
        key = (obj, *self._unpack_addr(addr_ptr))
        return 1 if key in self.properties else 0

    def AudioObjectGetPropertyData(self, obj, addr_ptr, _qs, _qd, size_ptr, out_ptr):
        key = (obj, *self._unpack_addr(addr_ptr))
        if key not in self.properties:
            return -1
        kind, val = self.properties[key]
        if kind == "u32":
            ctypes.cast(out_ptr, ctypes.POINTER(ctypes.c_uint32)).contents.value = val
            ctypes.cast(size_ptr, ctypes.POINTER(ctypes.c_uint32)).contents.value = 4
        elif kind == "f32":
            ctypes.cast(out_ptr, ctypes.POINTER(ctypes.c_float)).contents.value = val
            ctypes.cast(size_ptr, ctypes.POINTER(ctypes.c_uint32)).contents.value = 4
        else:
            return -1
        return 0


class MacOSVolumeTest(unittest.TestCase):
    def setUp(self):
        self.mod = _load_builtin_module()
        _FakeCoreAudio.addr_type = self.mod._AudioObjectPropertyAddress

    def test_volume_state_reads_coreaudio_without_osascript(self):
        fake = _FakeCoreAudio(
            {
                (1, _fourcc("dOut"), _fourcc("glob"), 0): ("u32", 85),
                (1, _fourcc("dIn "), _fourcc("glob"), 0): ("u32", 97),
                (85, _fourcc("vmvc"), _fourcc("outp"), 0): ("f32", 0.2975),
                (85, _fourcc("mute"), _fourcc("outp"), 0): ("u32", 0),
                (97, _fourcc("volm"), _fourcc("inpt"), 1): ("f32", 0.94),
            }
        )
        with (
            mock.patch.object(self.mod, "_coreaudio_lib", return_value=fake),
            mock.patch.object(
                self.mod,
                "_script",
                side_effect=AssertionError("osascript must not run"),
            ),
        ):
            self.assertEqual(self.mod.volume_state(), (0.3, False, 0.94))

    def test_volume_state_falls_back_to_volm_and_defaults_muted_false(self):
        fake = _FakeCoreAudio(
            {
                (1, _fourcc("dOut"), _fourcc("glob"), 0): ("u32", 42),
                (42, _fourcc("volm"), _fourcc("outp"), 1): ("f32", 0.72),
            }
        )
        with (
            mock.patch.object(self.mod, "_coreaudio_lib", return_value=fake),
            mock.patch.object(
                self.mod,
                "_script",
                side_effect=AssertionError("osascript must not run"),
            ),
        ):
            self.assertEqual(self.mod.volume_state(), (0.72, False, None))

    def test_volume_state_no_devices_skips_osascript(self):
        fake = _FakeCoreAudio({})
        with (
            mock.patch.object(self.mod, "_coreaudio_lib", return_value=fake),
            mock.patch.object(
                self.mod,
                "_script",
                side_effect=AssertionError("osascript must not run"),
            ),
        ):
            self.assertEqual(self.mod.volume_state(), (None, None, None))

    def test_volume_state_falls_back_to_osascript_when_coreaudio_unavailable(self):
        with (
            mock.patch.object(self.mod, "_coreaudio_lib", return_value=None),
            mock.patch.object(
                self.mod, "_script", return_value="45|true|missing value"
            ),
        ):
            self.assertEqual(self.mod.volume_state(), (0.45, True, None))

    @unittest.skipUnless(sys.platform == "darwin", "CoreAudio framework is macOS-only")
    def test_live_darwin_coreaudio_returns_valid_tuple(self):
        res = self.mod._coreaudio_volume_state()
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
