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

"""Records the pinned Python Freefall pointer pieces that need no server
(freefall/point/wire.py, gestures.py, and the URL and config checks in
point/__init__.py and point/dexter.py): every client message's bytes,
decoding server messages (crafted and malformed), gestures from mouse rows,
lanes of gestures to lines, URL parsing and checks, loopback, and choosing
a pointer from its settings.

    /tmp/ff/bin/python -I record_pointer.py pointer.json
"""

import hashlib
import json
import math
import sys
from pathlib import Path
from types import SimpleNamespace
from urllib.parse import urlsplit

import msgpack

from freefall.point import PointerError, get_pointer, guard_for, pointer_url
from freefall.point import dexter, gestures, wire
from freefall.point.wire import Rect

ENCODE = [
    ("config", ["freefall-0.2.0"]),
    ("config", [""]),
    ("view", [[0, 0, 1512, 982], [10, 20, 300, 200]]),
    ("view", [[-5, -6, 70000, 1], [2**31, 0, 1, 1]]),
    ("warmup", ["ffd8" + "00" * 300 + "ffd9"]),
    ("warmup", [""]),
    ("session", ["session_begin", "s_1"]),
    ("session", ["session_end", "abc-_9"]),
    ("session", ["bad", "s1"]),
    ("session", ["session_begin", ""]),
    ("session", ["session_begin", "a" * 64]),
    ("session", ["session_begin", "a" * 65]),
    ("session", ["session_begin", "bad id"]),
    ("session", ["session_begin", "\u00e9t\u00e9"]),
    ("instruction", ["s1", "Click Apply", 7]),
    ("instruction", ["s1", "   ", 1]),
    ("instruction", ["s1", "Cliquez sur \u00ab Appliquer \u00bb \u2705", 2**40]),
    ("instruction", ["s1", "x" * 40, -1]),
    ("instruction", ["s1", "y" * 300, 0]),
    ("instruction", ["s1", {"repeat": "z", "times": 70000}, 128]),
    ("obs", ["s1", "ffd8ffd9", [0.5, 0.25, 0.0, 1.0, -0.5], 3, 1.25, True]),
    (
        "obs",
        ["s1", {"repeat": "00", "times": 70000}, [0, 0, 0, 0, 0], 2**32, 0.0, False],
    ),
    ("obs", ["s1", "", [0.1, 0.2, 0.3, 0.4], 1, 0.0, False]),
    ("keepalive", []),
    ("instruction", ["s1", "x", 127]),
    ("instruction", ["s1", "x", 128]),
    ("instruction", ["s1", "x", -32]),
    ("instruction", ["s1", "x", -33]),
    ("instruction", ["s1", "x", 0]),
]

# Generic msgpack values, typed so both sides build the same thing.
INTS = [
    0,
    1,
    127,
    128,
    255,
    256,
    65535,
    65536,
    2**32 - 1,
    2**32,
    2**63 - 1,
    2**63,
    2**64 - 1,
    -1,
    -31,
    -32,
    -33,
    -128,
    -129,
    -32768,
    -32769,
    -(2**31),
    -(2**31) - 1,
    -(2**63),
]
PACK = (
    [["int", str(i)] for i in INTS]
    + [["str*", "a", n] for n in (0, 31, 32, 255, 256, 65535, 65536)]
    + [
        ["str", "é✅"],
        ["bin", ""],
        ["bin*", "00", 255],
        ["bin*", "00", 256],
        ["bin*", "00", 65536],
    ]
    + [
        ["float", 0.0],
        ["float", -0.0],
        ["float", 1.5],
        ["float", 1e300],
        ["nil"],
        ["bool", True],
        ["bool", False],
    ]
    + [["list*", n] for n in (0, 15, 16, 255, 256, 65536)]
    + [["map*", n] for n in (0, 15, 16, 70000)]
    + [["list", [["map", [[["str", "a"], ["list", [["nil"], ["bin", "ff"]]]]]]]]]
)


def build(v):
    match v[0]:
        case "int":
            return int(v[1])
        case "str":
            return v[1]
        case "bin":
            return bytes.fromhex(v[1])
        case "float":
            return float(v[1])
        case "nil":
            return None
        case "bool":
            return v[1]
        case "list":
            return [build(x) for x in v[1]]
        case "map":
            return {build(k): build(x) for k, x in v[1]}
        case "str*":
            return v[1] * v[2]
        case "bin*":
            return bytes.fromhex(v[1]) * v[2]
        case "list*":
            return list(range(v[1]))
        case "map*":
            return {f"k{i}": i for i in range(v[1])}


def digest(b: bytes):
    """Bytes as hex; past 4 KiB, the first 16 bytes, the length and a SHA-256."""
    if len(b) <= 4096:
        return b.hex()
    return {
        "head": b[:16].hex(),
        "len": len(b),
        "sha256": hashlib.sha256(b).hexdigest(),
    }


def big(v):
    """A long test value written short: {"repeat": text, "times": n}."""
    return v["repeat"] * v["times"] if isinstance(v, dict) else v


def encode(fn, args):
    args = [big(a) for a in args]
    try:
        match fn:
            case "config":
                out = wire.config(*args)
            case "view":
                out = wire.view(Rect(*args[0]), Rect(*args[1]))
            case "warmup":
                out = wire.warmup(bytes.fromhex(args[0]))
            case "session":
                out = wire.session(*args)
            case "instruction":
                out = wire.instruction(*args)
            case "obs":
                sid, jpeg, state, frame_id, t, request = args
                out = wire.obs(
                    sid, bytes.fromhex(jpeg), tuple(state), frame_id, t, request
                )
            case "keepalive":
                out = wire.keepalive()
    except ValueError as exc:
        return {"error": str(exc)}
    return {"hex": digest(out)}


P = msgpack.packb
GOOD_CONFIG = {
    "type": "server_config",
    "protocol_version": 106,
    "control_hz": 30,
    "model": "dexter-1",
    "image_schedule": {
        "request_stride": 3,
        "images_per_request": 2,
        "image_stride": 1,
        "image_on_every_capture": False,
    },
    "play": {
        "button_threshold": 0.5,
        "cursor_deadzone": 0.002,
        "scroll_threshold": 0.4,
        "scroll_gain": 2,
    },
    "combine": {"name": "last"},
}
GOOD_ACTIONS = {
    "type": "actions",
    "session_id": "s1",
    "rows": [[0.5, 0.5, 0, 0, 0], [0.6, 0.4, 1, 0, 0]],
    "first_frame_id": 10,
    "read_frame_id": 9,
    "inference_ms": 41.5,
    "step_status": "none",
}


def with_(d, **kw):
    return {**d, **kw}


def without(d, k):
    return {x: v for x, v in d.items() if x != k}


DECODE = [
    P(GOOD_CONFIG),
    P(with_(GOOD_CONFIG, protocol_version=105)),
    P(with_(GOOD_CONFIG, protocol_version=106.0)),
    P(with_(GOOD_CONFIG, protocol_version=True)),
    P(without(GOOD_CONFIG, "protocol_version")),
    P(with_(GOOD_CONFIG, protocol_version="106")),
    P(with_(GOOD_CONFIG, control_hz=0)),
    P(with_(GOOD_CONFIG, control_hz=241)),
    P(with_(GOOD_CONFIG, control_hz=30.0)),
    P(with_(GOOD_CONFIG, control_hz=True)),
    P(without(GOOD_CONFIG, "play")),
    P(with_(GOOD_CONFIG, combine=[])),
    P(with_(GOOD_CONFIG, model=5)),
    P(without(GOOD_CONFIG, "model")),
    P(
        with_(
            GOOD_CONFIG, play={**GOOD_CONFIG["play"], "button_threshold": float("nan")}
        )
    ),
    P(with_(GOOD_CONFIG, play={**GOOD_CONFIG["play"], "scroll_gain": True})),
    P(
        with_(
            GOOD_CONFIG,
            image_schedule={
                **GOOD_CONFIG["image_schedule"],
                "image_on_every_capture": 1,
            },
        )
    ),
    P(
        with_(
            GOOD_CONFIG,
            image_schedule={**GOOD_CONFIG["image_schedule"], "request_stride": 1001},
        )
    ),
    P(
        with_(
            GOOD_CONFIG, play={**GOOD_CONFIG["play"], "cursor_deadzone": float("inf")}
        )
    ),
    P(without(without(GOOD_CONFIG, "play"), "image_schedule")),
    P(without(without(GOOD_CONFIG, "combine"), "play")),
    P(with_(without(GOOD_CONFIG, "combine"), control_hz=0)),
    P({"type": "view_set", "capture": {"x": 0, "y": 0, "w": 1512, "h": 982}}),
    P({"type": "view_set", "capture": {"x": 0, "y": 0, "w": 0, "h": 982}}),
    P({"type": "view_set", "capture": {"x": 2**20 + 1, "y": 0, "w": 5, "h": 5}}),
    P({"type": "view_set", "capture": {"x": -(2**20), "y": 0, "w": 5, "h": 5}}),
    P({"type": "view_set", "capture": {"x": 0, "y": 0, "w": 5}}),
    P({"type": "view_set"}),
    P({"type": "view_refused", "reason": "no display"}),
    P({"type": "view_refused", "reason": "\u00e9" * 400}),
    P({"type": "view_refused", "reason": 5}),
    P({"type": "warmup_done"}),
    P({"type": "keepalive", "extra": [1, 2]}),
    P({"type": "session_ready", "session_id": "s1"}),
    P({"type": "session_ready", "session_id": "bad id"}),
    P({"type": "session_ended", "session_id": "x" * 64}),
    P({"type": "session_ended", "session_id": "x" * 65}),
    P({"type": "obs_ack", "session_id": "s1", "frame_id": 12}),
    P({"type": "obs_ack", "session_id": "s1", "frame_id": 2**53 + 1}),
    P({"type": "obs_ack", "session_id": "s1", "frame_id": -(2**53)}),
    P(GOOD_ACTIONS),
    P(with_(GOOD_ACTIONS, step_status=None)),
    P(without(GOOD_ACTIONS, "step_status")),
    P(with_(GOOD_ACTIONS, step_status="done")),
    P(with_(GOOD_ACTIONS, step_status=["x"])),
    P(with_(GOOD_ACTIONS, step_status=3)),
    P(with_(GOOD_ACTIONS, step_status=b"none")),
    P(with_(GOOD_ACTIONS, rows=[])),
    P(with_(GOOD_ACTIONS, rows=[[0, 0, 0, 0, 0]] * 64)),
    P(with_(GOOD_ACTIONS, rows=[[0, 0, 0, 0, 0]] * 65)),
    P(with_(GOOD_ACTIONS, rows=[[0, 0, 0, 0]])),
    P(with_(GOOD_ACTIONS, rows=[[0, 0, 0, 0, "x"]])),
    P(with_(GOOD_ACTIONS, rows=[[0, 0, 0, 0, True]])),
    P(with_(GOOD_ACTIONS, rows=[[0, 0, 0, 0, float("inf")]])),
    P(with_(GOOD_ACTIONS, rows=[(1, 2, 3, 4, 5)])),
    P(with_(GOOD_ACTIONS, rows=[[0, 0, 0, 0, 0]], step_status="bad")),
    P(with_(GOOD_CONFIG, play={**GOOD_CONFIG["play"], "button_threshold": 2.0})),
    P(with_(GOOD_CONFIG, play={**GOOD_CONFIG["play"], "button_threshold": -0.5})),
    P(with_(GOOD_CONFIG, play={**GOOD_CONFIG["play"], "scroll_threshold": 5.0})),
    P(with_(GOOD_CONFIG, play={**GOOD_CONFIG["play"], "cursor_deadzone": -1.0})),
    P(with_(GOOD_CONFIG, play={**GOOD_CONFIG["play"], "scroll_gain": 1e9})),
    P(with_(GOOD_CONFIG, play={**GOOD_CONFIG["play"], "scroll_gain": -2.0})),
    P(with_(GOOD_CONFIG, play={**GOOD_CONFIG["play"], "scroll_gain": 0.0})),
    P(with_(GOOD_ACTIONS, rows=[[5.0, 0.5, 0, 0, 0]])),
    P(with_(GOOD_ACTIONS, rows=[[-0.1, 0.5, 0, 0, 0]])),
    P(with_(GOOD_ACTIONS, rows=[[0.5, 1.5, 0, 0, 0]])),
    P(with_(GOOD_ACTIONS, rows=[[0.5, 0.5, 2.0, 0, 0]])),
    P(with_(GOOD_ACTIONS, rows=[[0.5, 0.5, 0, -1.0, 0]])),
    P(with_(GOOD_ACTIONS, rows=[[0.5, 0.5, 0, 0, 3.0]])),
    P(with_(GOOD_ACTIONS, rows=[[0.5, 0.5, 0, 0, -1.5]])),
    P(with_(GOOD_ACTIONS, rows=[[0.5, 0.5, 0, 0, -1.0], [0.5, 0.5, 0, 0, -0.6]])),
    P(with_(GOOD_ACTIONS, first_frame_id=9)),
    P(with_(GOOD_ACTIONS, first_frame_id=8)),
    P(with_(GOOD_ACTIONS, session_id="s 1")),
    P(with_(GOOD_ACTIONS, inference_ms="fast")),
    P(with_(GOOD_ACTIONS, rows=[[1e300, -1e300, 2**60, -(2**63), 0.1]])),
    P({"type": "bogus"}),
    P({"type": 5}),
    P({"kind": "actions"}),
    P([1, 2]),
    P("server_config"),
    P({"type": "unexpected \u00e9"}),
    msgpack.packb({"type": "keepalive"}, use_single_float=True),
    msgpack.packb(with_(GOOD_ACTIONS, inference_ms=41.5), use_single_float=True),
    b"",
    b"\xc1",
    b"\x81\xa4type",
    b"\x81\xa4type\xa9keepalive\x00",
    b"\x81\x01\xa9keepalive",
    b"\x81\xa4type\xa2\xff\xfe",
    b"\x81\xc4\x04type\xa9keepalive",
    b"\x82\xa4type\xa9keepalive\xa4type\xabwarmup_done",
    b"\x81\xa4type\xd4\x05\x01",
    b"\xdc\xff\xff",
    b"not msgpack at all",
]


def jsonable(x):
    if isinstance(x, float):
        return {"f": repr(x)} if not math.isfinite(x) else x
    if isinstance(x, (list, tuple)):
        return [jsonable(v) for v in x]
    return x


def decoded(data):
    try:
        kind, value = wire.decode(data)
    except wire.WireError as exc:
        return {"error": str(exc)}
    if isinstance(value, wire.ServerConfig):
        value = {k: getattr(value, k) for k in value.__dataclass_fields__}
    elif isinstance(value, Rect):
        value = value.to_map()
    elif isinstance(value, wire.Actions):
        value = {k: jsonable(getattr(value, k)) for k in value.__dataclass_fields__}
    elif isinstance(value, tuple):
        value = list(value)
    return {"kind": kind, "value": value}


R = lambda x=0.5, y=0.5, l=0.0, r=0.0, s=0.0: [x, y, l, r, s]  # noqa: E731
CLASSIFY = [
    ([R()], False),
    ([R(l=1)], False),
    ([R(l=1)], True),
    ([R(), R(l=1)], False),
    ([R(l=1), R()], False),
    ([R(l=1), R(), R(l=1)], False),
    ([R(l=1), R(l=1)], False),
    ([R(l=1), R(l=1)], True),
    ([R(), R()], True),
    ([R(r=0.6)], False),
    ([R(r=0.5)], False),
    ([R(l=0.5)], False),
    ([R(l=0.51)], False),
    ([R(s=1.5)], False),
    ([R(s=-2.4)], False),
    ([R(s=0.3)], False),
    ([R(s=0.45), R(s=0.45)], False),
    ([R(s=0.4)], False),
    ([R(s=-0.4)], False),
    ([R(s=0.2), R(s=0.6)], False),
    ([R(x=-0.2, y=1.3, l=1)], False),
    ([R(l=1), R(), R(l=1), R(), R(l=1)], False),
    ([R(l=1)], False, 0.9),
    ([R(s=0.5)], False, 0.5, 0.5, 0.5),
    ([R(s=0.9)], False, 0.5, 0.5, 3.0),
    ([R(s=-0.9)], False, 0.5, 0.5, 0.25),
    ([R(s=1.0)] * 64, False, 0.5, 0.5, 100.0),
    ([R(s=-1.0)] * 64, False, 0.5, 0.5, 100.0),
]
TO_PX = [
    (0, 0, [0, 0, 100, 50]),
    (1, 1, [0, 0, 100, 50]),
    (0.5, 0.5, [0, 0, 100, 50]),
    (0.005, 0.01, [0, 0, 100, 50]),
    (0.015, 0.03, [0, 0, 100, 50]),
    (0.025, 0.05, [10, 20, 100, 50]),
    (-1, 2, [10, 20, 100, 50]),
    (0.1234, 0.9876, [3, 7, 1511, 981]),
    (0.5, 0.5, [-100, -50, 201, 101]),
]
LANES = [
    [
        ("move", 0.1, 0.1),
        ("move", 0.11, 0.1),
        ("move", 0.2, 0.2),
        ("click", 0.2, 0.2),
        ("move", 0.21, 0.2),
    ],
    [("hold", 0.1, 0.1), ("hold", 0.5, 0.5), ("release", 0.6, 0.6)],
    [("hold", 0.1, 0.1), ("release", 0.11, 0.1)],
    [("release", 0.3, 0.3)],
    [("hold", 0.1, 0.1), ("click", 0.4, 0.4), ("release", 0.5, 0.5)],
    [
        ("double", 0.5, 0.5),
        ("right", 0.2, 0.8),
        ("scroll", 0.5, 0.5, 3),
        ("scroll", 0.5, 0.5, -2),
    ],
    [("move", 0.5, 0.5), ("hold", 0.5, 0.5), ("move", 0.52, 0.5), ("move", 0.6, 0.6)],
    [("hold", 0.0, 0.0), ("release", 1.0, 1.0), ("move", 1.0, 1.0)],
    [("hold", 0.1, 0.1), ("release", 0.115, 0.1)],
    [("hold", 0.1, 0.1), ("release", 0.12, 0.1)],
    [("move", 0.1, 0.1), ("move", 0.11, 0.1), ("move", 0.105, 0.1)],
]
TWICE = [
    ([R(l=1), R(), R(l=1)], 0.5),
    ([R(l=1), R(l=1)], 0.5),
    ([R(r=1), R(), R(r=1)], 0.5),
    ([R(l=0.5), R(), R(l=0.5)], 0.5),
    ([R(l=0.4), R(), R(l=0.4)], 0.5),
    ([R(l=1), R(r=1)], 0.5),
    ([], 0.5),
    ([R(l=1)], 0.5),
]
URLS = [
    "ws://127.0.0.1:8770/ws",
    "wss://dexter.example.com/ws",
    "ws://localhost/ws",
    "WS://LOCALHOST:1/ws",
    "ws://[::1]:8770/ws",
    "ws://[::ffff:127.0.0.1]/ws",
    "ws://[fe80::1%25en0]:1/ws",
    "ws://[fe80::1%en0]/ws",
    "ws://[127.0.0.1]/ws",
    "ws://[v1.x]/ws",
    "ws://[vz.x]/ws",
    "ws://[::1/ws",
    "ws://::1]/ws",
    "ws://a[::1]/ws",
    "ws://[::1]x/ws",
    "http://127.0.0.1/ws",
    "ws://127.0.0.1/",
    "ws://127.0.0.1/ws?x=1",
    "ws://127.0.0.1/ws#f",
    "ws://user:pw@127.0.0.1/ws",
    "ws://user@127.0.0.1/ws",
    "ws://127.0.0.1/ws/@x",
    "ws://127.0.0.1@/ws",
    "ws:///ws",
    "ws:/ws",
    "127.0.0.1:8770/ws",
    "",
    "  ws://127.0.0.1/ws",
    "ws://127.0.0.1/ws  ",
    "ws://127.\t0.0.1/ws",
    "ws://10.0.0.5:8770/ws",
    "ws://192.168.1.2/ws",
    "ws://dexter.local/ws",
    "wss://10.0.0.5/ws",
    "ws://127.1.2.3/ws",
    "ws://0177.0.0.1/ws",
    "ws://ex\uff0fample/ws",
    "ws://\u00e9xample/ws",
    "ws://ex\uff20ample.com/ws",
    "1ws://x/ws",
    "w+s://x/ws",
    "ws://:8770/ws",
    "ws://127.0.0.1:abc/ws",
    "ws://[FE80::1%EN0]/ws",
    "ws://[::1%Lo0]:1/ws",
    "ws://127.0.0.1/a@b/ws",
    "ws://127.0.0.1/ws@x",
    "ws://127.0.0.1?a@b/ws",
]
HOSTS = [
    None,
    "",
    "localhost",
    "LocalHost",
    "127.0.0.1",
    "127.9.9.9",
    "::1",
    "::ffff:127.0.0.1",
    "::ffff:10.0.0.1",
    "10.0.0.1",
    "0.0.0.0",
    "::",
    "fe80::1",
    "::1%lo0",
    "127.0.0.1%lo0",
    "localhost.",
    "01.0.0.1",
    "example.com",
]
SPECS = [
    ("", "", False, ""),
    ("off", "ws://10.0.0.5/ws", False, ""),
    (" None ", "", False, ""),
    ("dexter", "", False, ""),
    ("dexter", "ws://127.0.0.1:8770/ws", False, ""),
    ("Dexter : ws://127.0.0.1:1/ws ", "", False, ""),
    ("dexter:ws://10.0.0.5:8770/ws", "", False, ""),
    ("dexter:ws://10.0.0.5:8770/ws", "", True, ""),
    ("dexter:wss://10.0.0.5/ws", "", False, ""),
    ("pointy", "", False, ""),
    ("dexter:http://x/ws", "", False, ""),
    ("dexter:ws://u:p@x/ws", "", False, ""),
    ("dexter", "ws://127.0.0.1/ws", False, "0,0,100,200"),
    ("dexter", "ws://127.0.0.1/ws", False, " 1 , +2,3_0,4"),
    ("dexter", "ws://127.0.0.1/ws", False, "1,2,3"),
    ("dexter", "ws://127.0.0.1/ws", False, "1,2,3,x"),
    ("dexter", "ws://127.0.0.1/ws", False, "1,2,3,4,5"),
    ("dexter", "", False, "1,2"),
    ("dexter:", "ws://127.0.0.1/ws", False, ""),
    ("dexter", "ws://127.0.0.1/ws", False, "1__0,0,1,1"),
    ("dexter", "ws://127.0.0.1/ws", False, "_1,0,1,1"),
    ("dexter", "ws://127.0.0.1/ws", False, "\u0661\u0662,\u00a01,-3,\u2007 7"),
    ("dexter", "ws://127.0.0.1/ws", False, "1.0,0,1,1"),
    ("dexter", "ws://127.0.0.1/ws", False, "0x1,0,1,1"),
    ("dexter", "ws://127.0.0.1/ws", False, "1_,0,1,1"),
    ("dexter", "ws://127.0.0.1/ws", False, "-0,+0,- 1,1"),
    ("dexter", "ws://127.0.0.1/ws", False, "300,220,100,80"),
    ("dexter", "ws://127.0.0.1/ws", False, "100,220,300,80"),
    ("dexter", "ws://127.0.0.1/ws", False, "100,80,100,220"),
    ("dexter", "ws://127.0.0.1/ws", False, "100,80,300,80"),
    ("dexter", "ws://127.0.0.1/ws", False, "-5,0,100,100"),
    ("dexter", "ws://127.0.0.1/ws", False, "0,0,0,0"),
]


def split(url):
    try:
        p = urlsplit(url)
        return {
            "scheme": p.scheme,
            "netloc": p.netloc,
            "path": p.path,
            "query": p.query,
            "fragment": p.fragment,
            "username": p.username,
            "password": p.password,
            "hostname": p.hostname,
        }
    except ValueError:
        return "err"


def outcome(fn):
    try:
        return {"ok": fn()}
    except (PointerError, ValueError) as exc:
        return {"error": str(exc)}


def pointer(spec, url, allow, box):
    cfg = SimpleNamespace(
        dexter_url=url,
        dexter_allow_cleartext=allow,
        pointer_guard_box=box,
        pointer_max_seconds=20.0,
        pointer_max_presses=2,
        api_key=lambda vendor: None,
    )
    try:
        p = get_pointer(spec, cfg)
    except (PointerError, ValueError) as exc:
        return {"error": str(exc)}
    if p is None:
        return {"ok": None}
    guard = None
    if box:
        x0, y0, x1, y1 = (int(v) for v in box.split(","))
        guard = [x0, y0, x1, y1]
    assert (guard is None) == (guard_for(cfg) is None)
    return {"ok": {"url": p.url, "guard": guard}}


def main():
    out = {
        "encode": [{"fn": fn, "args": args, **encode(fn, args)} for fn, args in ENCODE],
        "pack": [[v, digest(msgpack.packb(build(v), use_bin_type=True))] for v in PACK],
        "decode": [{"hex": d.hex(), **decoded(d)} for d in DECODE]
        + [{"text": True, **decoded("keepalive")}],
        "classify": [
            {
                "rows": c[0],
                "held": c[1],
                "args": list(c[2:]),
                "gesture": (lambda g: [g.kind, g.x, g.y, g.ticks])(
                    gestures.classify(c[0], c[1], *c[2:])
                ),
            }
            for c in CLASSIFY
        ],
        "to_px": [
            [x, y, cap, list(gestures.to_px(x, y, Rect(*cap)))] for x, y, cap in TO_PX
        ],
        "lanes": [],
        "twice": [[rows, t, gestures.presses_twice(rows, t)] for rows, t in TWICE],
        "urls": [
            {
                "url": u,
                "split": split(u),
                "check": outcome(lambda u=u: dexter.check_url(u)),
                "cleartext": outcome(lambda u=u: dexter.cleartext_remote(u)),
            }
            for u in URLS
        ],
        "hosts": [[h, dexter.is_loopback(h)] for h in HOSTS],
        "specs": [
            {
                "spec": s,
                "url": u,
                "allow": a,
                "box": b,
                **pointer(s, u, a, b),
                "pointer_url": outcome(
                    lambda s=s, u=u, a=a: pointer_url(
                        s, SimpleNamespace(dexter_url=u, dexter_allow_cleartext=a)
                    )
                ),
            }
            for s, u, a, b in SPECS
        ],
    }
    for seq in LANES:
        lane = gestures.Lane(Rect(0, 0, 200, 100))
        steps = []
        for g in seq:
            kind, x, y, *ticks = g
            lines = lane.lines(gestures.Gesture(kind, x, y, *ticks))
            steps.append(
                {
                    "gesture": list(g),
                    "lines": lines,
                    "cursor": lane.cursor and list(lane.cursor),
                    "hold_from": lane.hold_from and list(lane.hold_from),
                }
            )
        out["lanes"].append({"steps": steps, "sent": lane.sent})
    Path(sys.argv[1]).write_text(json.dumps(out, ensure_ascii=False, indent=1) + "\n")
    print({k: len(v) for k, v in out.items()})


if __name__ == "__main__":
    main()
