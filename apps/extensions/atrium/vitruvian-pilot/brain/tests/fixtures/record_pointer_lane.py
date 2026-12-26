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

"""Records the pinned Python Freefall pointer client (freefall/point/dexter.py
and the frame check it uses from freefall/privacy.py):

- request pacing (`_Steps`) over scripted calls;
- `PointResult.summary`;
- the frame Dexter sees: the capture cut out and the cursor drawn, as raw
  pixels before JPEG (`_encode`), and the lit area (`lit_bbox`);
- the privacy check (`lit_outside`, `check`) on lossless frames;
- whole runs against a scripted dexter-server, each run several times:
  only what every run agrees on is kept.

    /tmp/ff/bin/python -I record_pointer_lane.py pointer_lane.json
"""

import asyncio
import base64
import hashlib
import json
import random
import sys
from io import BytesIO
from pathlib import Path

import msgpack
import websockets
from PIL import Image

from freefall import privacy
from freefall.capture.ring import FrameRing
from freefall.point import dexter, wire
from freefall.point.dexter import DexterPointer, PointResult, _Steps
from freefall.point.wire import Rect
from freefall.types import Frame

RUNS = 5


# ------------------------------------------------------------------ images
def pattern(w, h, seed):
    """The busy picture both sides draw from a seed (no JPEG in between)."""
    im = Image.new("RGB", (w, h))
    px = im.load()
    for y in range(h):
        for x in range(w):
            px[x, y] = (
                (x * 31 + y * 17 + seed * 7) % 256,
                (x * x + y * 3 + seed) % 256,
                (x ^ y ^ seed) % 256,
            )
    return im


def painted(w, h, rects):
    """Black, with each [x0, y0, x1, y1, r, g, b] pasted in (x1, y1 exclusive)."""
    im = Image.new("RGB", (w, h))
    for x0, y0, x1, y1, r, g, b in rects:
        im.paste((r, g, b), (x0, y0, x1, y1))
    return im


def h(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


# ------------------------------------------------------------------ pacing
def record_steps(seed):
    rng = random.Random(seed)
    s = _Steps(rng.choice([1, 2, 3, 4, 6]))
    out = {"stride": s.stride, "ops": []}
    frame = 0
    for _ in range(60):
        frame += rng.choice([0, 1, 1, 2, 3, 7])
        op = rng.choice(["due", "due", "requested", "take"])
        if op == "due":
            out["ops"].append({"op": "due", "frame": frame, "out": s.due(frame)})
        elif op == "requested":
            s.requested(frame)
            out["ops"].append({"op": "requested", "frame": frame})
        else:
            n = rng.choice([1, 2, 3, 4, 8])
            rows = []
            for _ in range(n):
                rows.append(
                    [
                        rng.random(),
                        rng.random(),
                        rng.choice([0.0, 0.0, 1.0, 0.5, 0.49]),
                        rng.choice([0.0, 1.0]),
                        rng.choice([0.0, 0.0, 1.0, -1.0]),
                    ]
                )
            read = frame - rng.choice([0, 1, 2, 5])
            first = read + rng.choice([0, 1, 2, 3, 9])
            a = wire.Actions("s1", rows, first, read, 1.0, None)
            s.take(a, frame)
            out["ops"].append(
                {
                    "op": "take",
                    "frame": frame,
                    "rows": rows,
                    "first": first,
                    "read": read,
                }
            )
        out["ops"][-1]["state"] = {
            "last_request": s.last_request,
            "awaiting": s.awaiting,
            "request_after": s.request_after,
            "steps_end": s.steps_end,
            "rows": len(s.rows),
            "rows_digest": hashlib.sha256(
                json.dumps([[f, r] for f, r in s.rows]).encode()
            ).hexdigest()[:16],
        }
    return out


# ------------------------------------------------------------------ summary
SUMMARIES = [
    {"status": "done"},
    {"status": "error", "detail": "no frame"},
    {
        "status": "done",
        "steps": 3,
        "step_ms": [10.5, 2.5, 3.5],
        "inference_ms": [12.5, 12.5, 0.5],
        "setup_ms": 0.5,
        "first_press_ms": 1.5,
    },
    {
        "status": "timeout",
        "detail": "no done after 3 s",
        "steps": 2,
        "step_ms": [99.49999, 100.5],
        "setup_ms": 1234.5,
        "first_press_ms": 0.0,
    },
    {
        "status": "pressed",
        "steps": 1,
        "step_ms": [7.0],
        "inference_ms": [],
        "setup_ms": 2.5000001,
    },
    {
        "status": "stopped",
        "detail": "interrupted",
        "inference_ms": [1.0, 2.0, 3.0, 4.0],
        "setup_ms": 3.5,
    },
    {
        "status": "impossible",
        "steps": 4,
        "step_ms": [4.0, 1.0, 3.0, 2.0],
        "setup_ms": 1e7,
        "first_press_ms": 123456.5,
    },
]


# ------------------------------------------------------------------ frames
def record_encode():
    out = []
    p = DexterPointer("ws://127.0.0.1:1/ws")
    real_save = Image.Image.save
    cases = []
    for seed, (w, hh) in enumerate([(120, 90), (64, 48), (33, 21)]):
        for cap in (
            [0, 0, w, hh],
            [5, 7, w - 10, hh - 9],
            [w - 20, hh - 15, 20, 15],
            [1, 1, 30, 20],
        ):
            for cur in (
                [cap[0] + cap[2] // 2, cap[1] + cap[3] // 2],
                [cap[0], cap[1]],
                [cap[0] - 3, cap[1] - 5],
                [cap[0] + cap[2] - 1, cap[1] + cap[3] - 1],
                [cap[0] + cap[2] - 4, cap[1] + 2],
                [cap[0] + cap[2] + 30, cap[1]],
                None,
            ):
                cases.append((seed, w, hh, cap, cur, True))
        cases.append((seed, w, hh, [3, 4, 20, 10], [10, 8], False))
    for seed, w, hh, cap, cur, draw in cases:
        img = pattern(w, hh, seed)
        p.draw_cursor = draw
        seen = []

        def spy(self, fp, fmt=None, **kw):
            seen.append((self.size, self.mode, self.tobytes(), fmt, kw))
            return real_save(self, fp, fmt, **kw)

        Image.Image.save = spy
        try:
            jpeg = p._encode(img, Rect(*cap), tuple(cur) if cur else None)
        finally:
            Image.Image.save = real_save
        (size, mode, raw, fmt, kw) = seen[0]
        out.append(
            {
                "seed": seed,
                "w": w,
                "h": hh,
                "capture": cap,
                "cursor": cur,
                "draw": draw,
                "size": list(size),
                "mode": mode,
                "format": fmt,
                "quality": kw.get("quality"),
                "raw": h(raw),
                "jpeg_len": len(jpeg),
            }
        )
    return out


LIT = [
    (40, 30, []),
    (40, 30, [[5, 6, 10, 12, 200, 200, 200]]),
    (40, 30, [[0, 0, 1, 1, 255, 255, 255]]),
    (40, 30, [[39, 29, 40, 30, 255, 0, 0]]),
    (40, 30, [[3, 3, 9, 9, 25, 25, 25]]),  # L 25: lit
    (40, 30, [[3, 3, 9, 9, 24, 24, 24]]),  # L 24: not lit
    (40, 30, [[3, 3, 9, 9, 0, 0, 214]]),  # blue 214 -> L 24: not lit
    (40, 30, [[3, 3, 9, 9, 0, 0, 215]]),  # blue 215 -> L 25
    (40, 30, [[3, 3, 9, 9, 0, 41, 0]]),  # green 41 -> L 24
    (40, 30, [[3, 3, 9, 9, 0, 42, 0]]),  # green 42 -> L 25
    (40, 30, [[3, 3, 9, 9, 81, 0, 0]]),  # red 81 -> L 24
    (40, 30, [[3, 3, 9, 9, 82, 0, 0]]),  # red 82 -> L 25
    (40, 30, [[2, 20, 5, 25, 90, 90, 90], [30, 1, 38, 4, 255, 255, 0]]),
    (400, 300, [[100, 80, 300, 220, 200, 200, 200]]),
]


def record_lit():
    out = []
    for w, hh, rects in LIT:
        img = painted(w, hh, rects)
        out.append({"w": w, "h": hh, "rects": rects, "bbox": dexter.lit_bbox(img)})
    return out


PRIVACY = [
    (40, 30, [], [0, 0, 39, 29]),
    (40, 30, [[5, 5, 10, 10, 255, 255, 255]], [0, 0, 20, 20]),
    (40, 30, [[5, 5, 10, 10, 255, 255, 255]], [6, 6, 8, 8]),
    (40, 30, [[0, 0, 40, 30, 255, 255, 255]], [0, 0, 39, 29]),
    (40, 30, [[0, 0, 40, 30, 255, 255, 255]], [-10, -10, 100, 100]),
    (40, 30, [[0, 0, 40, 30, 255, 255, 255]], [10, 10, 9, 9]),
    (40, 30, [[0, 0, 40, 30, 255, 255, 255]], [0, 10, 5, 9]),  # y inverted
    (40, 30, [[0, 0, 40, 30, 255, 255, 255]], [6, 10, 5, 9]),  # both: x is named
    (40, 30, [[0, 0, 40, 30, 214, 214, 214]], [0, 0, 9, 9]),
    (40, 30, [[0, 0, 40, 30, 255, 255, 255]], [50, 50, 60, 60]),
    (
        40,
        30,
        [[30, 0, 40, 3, 200, 200, 200]],
        [0, 0, 29, 29],
    ),  # 30 of 1100 outside: 2.7%
    (40, 30, [[30, 0, 40, 2, 200, 200, 200]], [0, 0, 29, 29]),  # 20 of 1100: 1.8%
    (
        40,
        30,
        [[29, 0, 40, 2, 200, 200, 200]],
        [0, 0, 29, 29],
    ),  # 22 of 1100 = exactly 2%
    (40, 30, [[29, 0, 40, 3, 24, 24, 24]], [0, 0, 29, 29]),
    (
        40,
        30,
        [[29, 0, 40, 2, 200, 200, 200]],
        [0, 0, 9, 9],
    ),  # 22 of 1100 outside: exactly 2%, passes
    (40, 30, [[28, 0, 40, 2, 200, 200, 200]], [0, 0, 9, 9]),  # 24 of 1100: refused
    (400, 300, [[100, 80, 300, 220, 200, 200, 200]], [100, 80, 300, 220]),
    (
        400,
        300,
        [[100, 80, 300, 220, 200, 200, 200], [0, 0, 60, 60, 255, 255, 255]],
        [100, 80, 300, 220],
    ),
]


def record_privacy():
    out = []
    for w, hh, rects, box in PRIVACY:
        buf = BytesIO()
        painted(w, hh, rects).save(buf, "PNG")
        png = buf.getvalue()
        try:
            frac = privacy.lit_outside(png, tuple(box))
        except ValueError as exc:
            frac = None
        try:
            privacy.check(png, tuple(box))
            err = None
        except (RuntimeError, ValueError) as exc:
            err = f"{type(exc).__name__}: {exc}"
        out.append(
            {"w": w, "h": hh, "rects": rects, "box": box, "frac": frac, "error": err}
        )
    return out


def record_jpeg():
    """A PIL JPEG and the pixels PIL decodes from it; the RGB PIL encodes at
    quality 50 decoded again (Rust's codec is compared within a tolerance)."""
    img = pattern(64, 48, 3)
    buf = BytesIO()
    img.save(buf, "JPEG", quality=50)
    jpeg = buf.getvalue()
    with Image.open(BytesIO(jpeg), formats=["JPEG"]) as im:
        im.load()
        dec = im.convert("RGB").tobytes()
    return {
        "w": 64,
        "h": 48,
        "seed": 3,
        "jpeg": base64.b64encode(jpeg).decode(),
        "decoded": base64.b64encode(dec).decode(),
    }


# ------------------------------------------------------------------ runs
W, H = 400, 300
APP = (100, 80, 300, 220)


def masked_jpeg(outside=False, size=(W, H)):
    im = Image.new("RGB", size, "black")
    im.paste((200, 200, 200), APP)
    if outside:
        im.paste((255, 255, 255), (0, 0, 60, 60))
    buf = BytesIO()
    im.save(buf, "JPEG", quality=90)
    return buf.getvalue()


SERVER_CONFIG = dict(
    protocol_version=106,
    control_hz=30,
    image_schedule=dict(
        request_stride=4,
        images_per_request=1,
        image_stride=1,
        image_on_every_capture=True,
    ),
    play=dict(
        button_threshold=0.5, cursor_deadzone=0.0, scroll_threshold=0.5, scroll_gain=1.0
    ),
    combine=dict(name="play_steps", numbers={}),
    model="dexter-1-0.8b",
    allowed_features=[],
)


def rows(x, y, left=(0, 0, 0, 0), right=0, scroll=0):
    return [
        [
            x,
            y,
            float(left[i]),
            float(right if i == 0 else 0),
            float(scroll if i == 0 else 0),
        ]
        for i in range(4)
    ]


def pack(kind, **fields):
    return msgpack.packb({"type": kind, **fields}, use_bin_type=True)


class FakeDexter:
    """The scripted dexter-server (tests/test_pointer.py's, with knobs). The
    Rust test runs a port of it; `server` in each run says how to set it up."""

    def __init__(self, steps, server):
        self.steps = [list(s) for s in steps]
        self.server = server
        self.seen = []
        self.obs_sizes = set()
        self.headers = {}

    async def handler(self, ws):
        self.headers = {"authorization": ws.request.headers.get("Authorization")}
        srv = self.server
        views = 0
        async for data in ws:
            raw = msgpack.unpackb(data, raw=False)
            kind = raw["type"]
            self.seen.append((kind, {k: v for k, v in raw.items() if k != "frame"}))
            if kind == "config":
                cfg = dict(SERVER_CONFIG)
                if srv.get("combine"):
                    cfg["combine"] = dict(name=srv["combine"], numbers={})
                if "every_capture" in srv:
                    cfg["image_schedule"] = dict(
                        cfg["image_schedule"],
                        image_on_every_capture=srv["every_capture"],
                    )
                await ws.send(pack("server_config", **cfg))
            elif kind == "view":
                views += 1
                refuse = srv.get("refuse_views", 0)
                if views <= refuse:
                    await ws.send(pack("view_refused", reason=f"no {views}"))
                else:
                    await ws.send(
                        pack(
                            "view_set",
                            capture=dict(
                                zip("xywh", srv.get("capture", [50, 40, 300, 220]))
                            ),
                        )
                    )
            elif kind == "warmup":
                self.obs_sizes.add(Image.open(BytesIO(raw["frame"])).size)
                await ws.send(pack("warmup_done"))
            elif kind == "session_begin":
                await ws.send(pack("session_ready", session_id=raw["session_id"]))
            elif kind == "session_end":
                await ws.send(pack("session_ended", session_id=raw["session_id"]))
            elif kind == "obs":
                self.obs_sizes.add(Image.open(BytesIO(raw["frame"])).size)
                await ws.send(
                    pack(
                        "obs_ack",
                        session_id=raw["session_id"],
                        frame_id=raw["frame_id"],
                    )
                )
                if srv.get("keepalive"):
                    await ws.send(pack("keepalive"))
                if raw["request"] and self.steps:
                    step_rows, status = self.steps.pop(0)
                    if status == "!other_session":
                        await ws.send(
                            pack(
                                "actions",
                                session_id="someone_else",
                                rows=step_rows,
                                first_frame_id=raw["frame_id"] + 2,
                                read_frame_id=raw["frame_id"],
                                inference_ms=1.0,
                            )
                        )
                        continue
                    if status == "!view_set":
                        await ws.send(
                            pack("view_set", capture=dict(x=0, y=0, w=1, h=1))
                        )
                        continue
                    if status == "!close":
                        await ws.close()
                        return
                    msg = dict(
                        session_id=raw["session_id"],
                        rows=step_rows,
                        first_frame_id=raw["frame_id"] + 2,
                        read_frame_id=raw["frame_id"],
                        inference_ms=12.5,
                    )
                    if status:
                        msg["step_status"] = status
                    await ws.send(pack("actions", **msg))


C1 = (1, 0, 0, 0)
RUN_SCRIPTS = {
    "done": dict(
        steps=[
            (rows(0.5, 0.5), None),
            (rows(0.5, 0.5, left=C1), None),
            (rows(0.5, 0.5), "complete"),
        ]
    ),
    "dry_pressed": dict(
        steps=[(rows(0.2, 0.2), None), (rows(0.2, 0.2, left=(1, 0, 1, 0)), None)]
        + [(rows(0.2, 0.2), None)] * 20,
        stop_after_press=True,
    ),
    "guard_refused": dict(
        steps=[(rows(0.5, 0.5), "complete")], guard=[100, 80, 300, 220], outside=True
    ),
    "guard_ok": dict(steps=[(rows(0.5, 0.5), "complete")], guard=[100, 80, 300, 220]),
    "denied": dict(
        steps=[(rows(0.3, 0.3, left=C1), None)] + [(rows(0.3, 0.3), None)] * 20,
        dispatch_ok=False,
    ),
    "press_limit": dict(steps=[(rows(0.3, 0.3, left=C1), None)] * 20),
    "press_limit_3": dict(steps=[(rows(0.3, 0.3, left=C1), None)] * 20, max_presses=3),
    "scrolls": dict(
        steps=[(rows(0.4, 0.6, scroll=2.0), None)] * 3 + [(rows(0.4, 0.6), "complete")]
    ),
    "scroll_limit": dict(
        steps=[(rows(0.4, 0.6, scroll=-1.0), None)] * 20, max_scrolls=2
    ),
    "drag": dict(
        steps=[
            (rows(0.2, 0.2, left=(0, 1, 1, 1)), None),
            (rows(0.7, 0.6, left=(1, 1, 1, 1)), None),
            (rows(0.7, 0.6), None),
            (rows(0.7, 0.6), "complete"),
        ]
    ),
    "right_click": dict(
        steps=[(rows(0.6, 0.4, right=1), None), (rows(0.6, 0.4), "complete")]
    ),
    "impossible": dict(steps=[(rows(0.5, 0.5), None), (rows(0.5, 0.5), "impossible")]),
    "timeout": dict(steps=[(rows(0.5, 0.5), None)] * 200, max_seconds=1, timed=True),
    "view_refused_once": dict(
        steps=[(rows(0.5, 0.5), "complete")], server={"refuse_views": 1}
    ),
    "view_refused_twice": dict(steps=[], server={"refuse_views": 2}),
    "view_outside": dict(steps=[], server={"capture": [300, 200, 200, 200]}),
    "view_negative": dict(steps=[], server={"capture": [-1, 0, 10, 10]}),
    "view_whole": dict(
        steps=[(rows(0.1, 0.9, left=C1), None), (rows(0.1, 0.9), "complete")],
        server={"capture": [0, 0, 400, 300]},
    ),
    "not_step_model": dict(steps=[], server={"combine": "average"}),
    "not_every_capture": dict(steps=[], server={"every_capture": False}),
    "other_session": dict(steps=[(rows(0.5, 0.5), "!other_session")]),
    "unexpected": dict(steps=[(rows(0.5, 0.5), "!view_set")]),
    "empty_instruction": dict(steps=[], instruction="   "),
    "no_frame": dict(steps=[], no_frame=True),
    "unreachable": dict(steps=[], unreachable=True),
    "key": dict(steps=[(rows(0.5, 0.5), "complete")], key="sk-test-1"),
    "frame_resized": dict(
        steps=[(rows(0.3, 0.3, left=C1), None), (rows(0.6, 0.6, left=C1), None)]
        + [(rows(0.6, 0.6), None)] * 30,
        resize_after_first=True,
        timed=True,
    ),
    "guard_mid_run": dict(
        steps=[(rows(0.3, 0.3, left=C1), None), (rows(0.6, 0.6, left=C1), None)]
        + [(rows(0.6, 0.6), None)] * 30,
        guard=[100, 80, 300, 220],
        outside_after_first=True,
        timed=True,
    ),
    "ack_timeout": dict(
        steps=[(rows(0.5, 0.5, left=C1), None), (rows(0.5, 0.5), "complete")], hang=True
    ),
    "stopped": dict(steps=[(rows(0.5, 0.5), None)] * 200, stop_after_s=0.3, timed=True),
    "keepalives": dict(
        steps=[(rows(0.5, 0.5, left=C1), None), (rows(0.5, 0.5), "complete")],
        server={"keepalive": True},
    ),
    "at_threshold": dict(
        steps=[
            (rows(0.6, 0.4, left=(0.5, 0.5, 0.5, 0.5), right=0.5, scroll=0.5), None),
            # Elsewhere, so a button counted at the threshold above can
            # never pass for this press in the states the run reports.
            (rows(0.7, 0.3, left=(0.51, 0, 0, 0)), None),
            (rows(0.7, 0.3), "complete"),
        ]
    ),
    "odd_capture": dict(
        steps=[(rows(0.5, 0.5), "complete")], server={"capture": [51, 41, 299, 219]}
    ),
}


TIMED = ("steps", "inference_ms", "step_ms_count")


def collapse(seen):
    """The messages the server saw, with runs of obs counted, not listed."""
    out = []
    for kind, d in seen:
        if kind == "obs":
            if out and out[-1][0] == "obs*":
                out[-1][1] += 1
            else:
                out.append(["obs*", 1])
            continue
        d = dict(d)
        if "session_id" in d:
            sid = d["session_id"]
            d["session_id"] = (
                "<sid>" if sid.startswith("ff_") and len(sid) == 23 else sid
            )
        out.append([kind, d])
    return out


async def one_run(name, script):
    lines = []
    ring = FrameRing()
    if not script.get("no_frame"):
        ring.push(Frame(masked_jpeg(script.get("outside", False)), W, H, 0.0), seq=1)

    async def dispatch(line):
        lines.append(line)
        if script.get("hang"):
            await asyncio.Future()
        if len(lines) == 1 and script.get("resize_after_first"):
            await asyncio.sleep(0.4)
            ring.push(Frame(masked_jpeg(size=(W + 20, H)), W + 20, H, 1.0), seq=2)
            await asyncio.sleep(0.2)
        if len(lines) == 1 and script.get("outside_after_first"):
            await asyncio.sleep(0.4)
            ring.push(Frame(masked_jpeg(True), W, H, 1.0), seq=2)
            await asyncio.sleep(0.2)
        return script.get("dispatch_ok", True)

    fake = FakeDexter(script["steps"], script.get("server", {}))
    stop_at = [None]

    def should_stop():
        t = script.get("stop_after_s")
        return t is not None and asyncio.get_running_loop().time() >= stop_at[0]

    guard = None
    if script.get("guard"):
        box = tuple(script["guard"])
        guard = lambda jpeg: privacy.check(jpeg, box)  # noqa: E731 (point/__init__.py guard_for)
    old_step = dexter.STEP_TIMEOUT_S
    if script.get("hang"):
        dexter.STEP_TIMEOUT_S = 0.05
    try:
        async with websockets.serve(fake.handler, "127.0.0.1", 0) as srv:
            port = srv.sockets[0].getsockname()[1]
            url = (
                "ws://127.0.0.1:9/ws"
                if script.get("unreachable")
                else f"ws://127.0.0.1:{port}/ws"
            )
            p = DexterPointer(
                url,
                key=script.get("key"),
                guard=guard,
                max_seconds=script.get("max_seconds", 3),
                max_presses=script.get("max_presses", 2),
                max_scrolls=script.get("max_scrolls", 10),
                package_version="freefall-test",
            )
            stop_at[0] = asyncio.get_running_loop().time() + (
                script.get("stop_after_s") or 0
            )
            result = await p.point(
                script.get("instruction", 'Click the "Search" button'),
                frames=ring,
                dispatch=dispatch,
                should_stop=should_stop,
                stop_after_press=script.get("stop_after_press", False),
            )
            await asyncio.sleep(0.05)
    finally:
        dexter.STEP_TIMEOUT_S = old_step
    obs = [d for k, d in fake.seen if k == "obs"]
    fids = [o["frame_id"] for o in obs]
    return {
        "status": result.status,
        "detail": result.detail,
        "steps": result.steps,
        "inference_ms": result.inference_ms,
        "step_ms_count": len(result.step_ms),
        "lines": result.lines,
        "dispatched": lines,
        "first_press": result.first_press_ms is not None,
        "capture": result.capture.to_map() if result.capture else None,
        "seen": collapse(fake.seen),
        "seen_head": collapse(fake.seen)[:5],
        "seen_last": collapse(fake.seen)[-1:] if fake.seen else [],
        "obs_sizes": sorted(list(s) for s in fake.obs_sizes),
        "obs_state_len": sorted({len(o["state"]) for o in obs}),
        "obs_frame_ids_increase": fids == sorted(set(fids)),
        "obs_requests_some": any(o["request"] for o in obs) if obs else None,
        "first_state": obs[0]["state"] if obs else None,
        "states": sorted({tuple(o["state"]) for o in obs}),
        "authorization": fake.headers.get("authorization"),
    }


def possible_states(script, runs):
    """Every state a run of `script` could report: where it starts, and each
    scripted row as the client plays it (dexter.py `_play`, the thresholds of
    SERVER_CONFIG), a scroll also as reported once and cleared. Which of them
    a run reaches before the server says done is a matter of timing: a busy
    machine plays more of the rows before the answer arrives."""
    play = SERVER_CONFIG["play"]
    out = {tuple(r["first_state"]) for r in runs if r["first_state"]}
    for step_rows, _status in script["steps"]:
        for row in step_rows:
            state = (
                row[0],
                row[1],
                float(row[2] > play["button_threshold"]),
                float(row[3] > play["button_threshold"]),
                row[4] if abs(row[4]) >= play["scroll_threshold"] else 0.0,
            )
            out.add(state)
            out.add(state[:4] + (0.0,))
    return sorted(out)


def record_runs():
    out = {}
    for name, script in RUN_SCRIPTS.items():
        runs = [asyncio.run(one_run(name, script)) for _ in range(RUNS)]
        stable = {k: v for k, v in runs[0].items() if all(r[k] == v for r in runs[1:])}
        if script.get("timed"):
            # Ended by the clock: how many steps fit in the time is the
            # machine's speed, however steady it was here.
            for k in TIMED:
                stable.pop(k, None)
        out[name] = {
            "script": jsonable_script(script),
            "expect": stable,
            "varies": sorted(set(runs[0]) - set(stable)),
            "possible_states": possible_states(script, runs),
        }
        print(
            name,
            stable.get("status"),
            stable.get("detail"),
            "varies:",
            out[name]["varies"],
            file=sys.stderr,
        )
    return out


def jsonable_script(script):
    return {k: v for k, v in script.items()}


def main():
    out = {
        "steps": [record_steps(seed) for seed in range(12)],
        "summaries": [],
        "encode": record_encode(),
        "lit": record_lit(),
        "privacy": record_privacy(),
        "jpeg": record_jpeg(),
        "frames": {
            "inside": base64.b64encode(masked_jpeg()).decode(),
            "outside": base64.b64encode(masked_jpeg(True)).decode(),
            "wide": base64.b64encode(masked_jpeg(size=(W + 20, H))).decode(),
        },
        "consts": {
            "jpeg_quality": dexter.JPEG_QUALITY,
            "lit": dexter.LIT,
            "warmup_timeout_s": dexter.WARMUP_TIMEOUT_S,
            "step_timeout_s": dexter.STEP_TIMEOUT_S,
            "open_timeout_s": dexter.OPEN_TIMEOUT_S,
            "cursor": dexter.CURSOR,
            "presses": list(dexter.PRESSES),
            "max_lit_outside": privacy.MAX_LIT_OUTSIDE,
        },
    }
    for s in SUMMARIES:
        r = PointResult(
            s["status"],
            s.get("detail", ""),
            s.get("steps", 0),
            list(s.get("step_ms", [])),
            list(s.get("inference_ms", [])),
            [],
            s.get("setup_ms", 0.0),
            s.get("first_press_ms"),
        )
        out["summaries"].append({"in": s, "out": r.summary()})
    out["runs"] = record_runs()
    # privacy inputs (test_privacy_inputs.py)
    buf = BytesIO()
    painted(40, 30, [[10, 10, 30, 30, 255, 255, 255]]).save(buf, "PNG")
    frame_in = buf.getvalue()
    buf2 = BytesIO()
    painted(40, 30, [[0, 0, 40, 30, 255, 255, 255]]).save(buf2, "PNG")
    frame_all = buf2.getvalue()
    box_cases = []
    for pts in ([], [(10, 20, 30, 40)], [(0, 5, 10, 10), (20, 1, 5, 15)]):
        try:
            box_cases.append(
                {"points": [list(p) for p in pts], "ok": list(privacy.box_around(pts))}
            )
        except ValueError as exc:
            box_cases.append({"points": [list(p) for p in pts], "error": str(exc)})
    rects_cases = [
        {
            "rects": [["0", "0", "10", "10"], [0, 0, 10, 10]],
            "filtered": privacy._rects([["0", "0", "10", "10"], [0, 0, 10, 10]]),
        },
        {"rects": [[0, 0, None, 10]], "filtered": privacy._rects([[0, 0, None, 10]])},
        {"rects": [[0, 0, 10]], "filtered": privacy._rects([[0, 0, 10]])},
        {"rects": [[0, 0, True, 10]], "filtered": privacy._rects([[0, 0, True, 10]])},
        {"rects": [[10, 10, 20, 20]], "filtered": privacy._rects([[10, 10, 20, 20]])},
    ]
    out["privacy_inputs"] = {
        "box_around": box_cases,
        "filter_rects": rects_cases,
        "lit_outside_rects": [
            {
                "rects": [[0, 0, 10]],
                "frac": privacy.lit_outside_rects(frame_all, [[0, 0, 10]]),
            },
            {
                "rects": [[10, 10, 20, 20]],
                "frac": privacy.lit_outside_rects(frame_in, [[10, 10, 20, 20]]),
            },
        ],
    }
    Path(sys.argv[1]).write_text(
        json.dumps(out, indent=None, sort_keys=True, separators=(",", ":")) + "\n"
    )


if __name__ == "__main__":
    main()
