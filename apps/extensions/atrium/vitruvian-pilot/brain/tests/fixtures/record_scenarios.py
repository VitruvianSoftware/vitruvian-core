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

"""Records what the pinned Python Freefall brain does in scripted dry-run sessions.

For each scenario: the client events sent, the brain events received, and
every call the brain made to the model (messages and the images' sizes).
The Rust brain's parity tests replay the client side and must produce the
same events and the same model calls.

    uv venv /tmp/ff && uv pip install --python /tmp/ff/bin/python <freefall checkout> pillow
    /tmp/ff/bin/python -I record_scenarios.py <checkout>/protocol/freefall-protocol.v1.json scenarios.json out_dir/

scenarios.json: [{"name": ..., "provider": "fake:demo" | "fake:script", "replies": [...], "text": ...,
                  "escape_at": N (optional: answer the N-th computer.commands with Esc twice instead),
                  "frame": "pattern" (optional: a coloured screen instead of a white one),
                  "fail": {"N": "error"} (optional: the N-th computer.commands fails with this error),
                  "draw_before": [draw.event data] (optional: the client reports these before the task),
                  "draw_events": {"N": [draw.event data]} (optional: ... before answering the N-th computer.commands),
                  "then": [text, ...] (optional: more tasks, each sent when the one before has ended),
                  "pointer": {"steps": [[rows, status], ...], "server": {...}} (optional: `point` lines
                      go to record_pointer_lane.py's scripted dexter-server, set up so),
                  "config": {...} (optional: the brain's own settings, such as confirmations),
                  "owner_proof": hex (optional: the client proved the owner token; the brain's answer),
                  "unreliable": {"seed": N, "restart_after": M} (optional: each reply arrives through
                      Freefall's `unreliable()`: repeated, reordered and late chunks, started over),
                  "pieces": {"N": [chunk, ...]} (optional: the N-th model call's reply arrives as exactly
                      these chunks: a string, or {"text", "offset", "attempt"} for a Delta),
                  "break_after": {"N": [K, "error"]} (optional: the N-th model call sends its first K
                      chunks, then fails with this error),
                  "decider_answers": {name: answer} (optional: the fake decider's answers, as
                      FREEFALL_FAKE_ANSWERS gives them, such as {"step_done": 0.2}),
                  "confirm_answers": [bool, ...] (optional: the user's answers to the brain's
                      confirmation requests, in order; no by default),
                  "frames_after": {"N": {"kind": "changed" | "same", "captured": t, "changed_rect": [...],
                      "windows": n}} (optional: after answering the N-th computer.commands, the client
                      sends a new frame, its pixels changed or the same, and its metadata; with
                      "later": true, once the brain has reported that command's clock, so the
                      frame arrives after the command was sent),
                  "truncated": [N, ...] (optional: the N-th model call's "pieces" stop at the token
                      limit),
                  "acts": true (optional: the scripted model may act in Drive, which Freefall
                      keeps to real models),
                  "observed": {"N": {...}} (optional: merged into the N-th command's results'
                      observed, as a client reports what an open opened: {"open": "app"})}]

Every done check the brain asks the fake decider is kept (`decisions`: the
question, the text and the number of images).

A model call whose reply did not arrive in Freefall's plain pieces records
the chunks it sent (`pieces`), so a replay can send the same ones.

A fourth argument, names joined by commas, records only those scenarios.

Every client event sent after the first task's text carries `after_brain`:
how many brain events had been sent when the client sent it, so a replay
can send it at the same point.
"""

import asyncio
import base64
import importlib.util
import json
import os
import sys
import tempfile
from io import BytesIO
from pathlib import Path

from PIL import Image

from freefall.config import Config
from freefall.decide.fake import FakeDecider
from freefall.providers import fake
from freefall.server.session import HEADER, Session

# The scripted dexter-server (loaded by path: -I keeps this folder off sys.path).
_spec = importlib.util.spec_from_file_location(
    "record_pointer_lane", Path(__file__).with_name("record_pointer_lane.py")
)
lane = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(lane)

SPEC = json.loads(Path(sys.argv[1]).read_text())
SCENARIOS = json.loads(Path(sys.argv[2]).read_text())
OUT = Path(sys.argv[3])

CALLS: list = []
_stream = fake.FakeProvider.stream

DECISIONS: list = []  # the done checks asked of the fake decider
_decide = FakeDecider.decide


async def recording_decide(self, questions, *, text="", images=(), state=None):
    names = [q.name for q in questions]
    if "step_done" in names:
        DECISIONS.append({"questions": names, "text": text, "images": len(images)})
    return await _decide(self, questions, text=text, images=images, state=state)


FakeDecider.decide = recording_decide


FAIL_AT: dict = {}  # model call number -> ProviderError text (scenario "provider_error")
STREAM: dict = {}  # the scenario's "unreliable", "pieces" and "break_after"


def as_chunk(c):
    from freefall.providers.base import Delta

    if isinstance(c, str):
        return c
    return Delta(c["text"], c["offset"], c.get("attempt", 0))


def chunk_json(c):
    from freefall.providers.base import Delta

    if isinstance(c, Delta):
        return {"text": str(c), "offset": c.offset, "attempt": c.attempt}
    return c


async def streamed(chunks, call, brk):
    """Yields `chunks` (or the first K, then fails), noting each in `call`."""
    from freefall.providers.base import ProviderError

    call["pieces"] = []
    async for c in chunks:
        if brk is not None and len(call["pieces"]) == brk[0]:
            break
        call["pieces"].append(chunk_json(c))
        yield c
    if brk is not None:
        raise ProviderError(brk[1])


async def listed(provider, chunks, truncated=False):
    """Set chunks, with the clocks the fake provider keeps for its own."""
    from freefall.providers.base import StreamTiming

    provider.timing = StreamTiming()
    provider.timing.mark_headers()
    for c in chunks:
        provider.timing.mark_token()
        yield c
    provider.timing.truncated = truncated
    provider.timing.mark_done()


async def failing_stream(text):
    from freefall.providers.base import ProviderError

    raise ProviderError(text)
    yield ""  # an async generator, as a provider's stream is


def recording_stream(self, messages, *, images=(), **kw):
    CALLS.append(
        {
            "messages": [{"role": m.role, "content": m.content} for m in messages],
            "images": [
                {"seq": f.seq, "width": f.width, "height": f.height, "label": f.label}
                | (
                    {"jpeg_base64": base64.b64encode(f.jpeg).decode()}
                    if f.label
                    else {}
                )
                for f in images
            ],
        }
    )
    if (text := FAIL_AT.get(len(CALLS))) is not None:
        return failing_stream(text)
    n = str(len(CALLS))
    brk = STREAM.get("break_after", {}).get(n)
    if n in STREAM.get("pieces", {}):
        self.calls.append({"messages": messages, "images": len(images)})
        chunks = listed(
            self,
            [as_chunk(c) for c in STREAM["pieces"][n]],
            len(CALLS) in STREAM.get("truncated", []),
        )
        return streamed(chunks, CALLS[-1], brk)
    if "unreliable" in STREAM:
        self.unreliable_seed = STREAM["unreliable"]["seed"]
        self.restart_after = STREAM["unreliable"].get("restart_after")
        return streamed(_stream(self, messages, images=images, **kw), CALLS[-1], brk)
    if brk is not None:
        return streamed(_stream(self, messages, images=images, **kw), CALLS[-1], brk)
    return _stream(self, messages, images=images, **kw)


fake.FakeProvider.stream = recording_stream


class FakeWS:
    def __init__(self):
        self.text = []
        self.queue = asyncio.Queue()

    async def send(self, msg):
        if isinstance(msg, str):
            ev = json.loads(msg)
            self.text.append(ev)
            await self.queue.put(ev)


def jpeg(w=128, h=96, pattern=False):
    """The screen: plain white, or a smooth colour pattern where crops differ."""
    img = Image.new("RGB", (w, h), "white")
    if pattern:
        img.putdata(
            [
                ((x * 2) % 256, (y * 2) % 256, (x + y) % 256)
                for y in range(h)
                for x in range(w)
            ]
        )
    b = BytesIO()
    img.save(b, "JPEG")
    return b.getvalue()


async def record(sc):
    CALLS.clear()
    if sc["provider"] == "fake:script":
        f = tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False)
        f.write("\n---\n".join(sc["replies"]))
        f.close()
        os.environ["FREEFALL_FAKE_SCRIPT_FILE"] = f.name
    else:
        os.environ.pop("FREEFALL_FAKE_SCRIPT_FILE", None)
    ws = FakeWS()
    sent = []
    started = False
    FAIL_AT.clear()
    FAIL_AT.update({int(k): v for k, v in sc.get("provider_error", {}).items()})
    STREAM.clear()
    STREAM.update(
        {
            k: sc[k]
            for k in ("unreliable", "pieces", "break_after", "truncated")
            if k in sc
        }
    )
    DECISIONS.clear()
    if "decider_answers" in sc:
        os.environ["FREEFALL_FAKE_ANSWERS"] = json.dumps(sc["decider_answers"])
    else:
        os.environ.pop("FREEFALL_FAKE_ANSWERS", None)
    space = sc.get("space", "auto")
    decider = sc.get("decider", "fake")
    # Each session's own data folder: the per-app notes file the scenario
    # gives (`app_notes`: app -> lines, written as Freefall writes it), or none.
    data_dir = tempfile.mkdtemp(prefix="ff-scenario.")
    notes_file = None
    if "app_notes" in sc:
        notes_file = json.dumps(
            {"version": 1, "apps": sc["app_notes"]}, ensure_ascii=False, indent=2
        )
        (Path(data_dir) / "app-notes.json").write_text(notes_file, encoding="utf-8")
    pointer_server = None
    extra = {}
    if "pointer" in sc:
        import websockets

        dexter = lane.FakeDexter(
            sc["pointer"]["steps"], sc["pointer"].get("server", {})
        )
        pointer_server = await websockets.serve(dexter.handler, "127.0.0.1", 0)
        port = pointer_server.sockets[0].getsockname()[1]
        extra["pointer"] = f"dexter:ws://127.0.0.1:{port}/ws"
    s = Session(
        Config(
            provider=sc["provider"],
            decider=decider,
            stt="fake:search",
            coordinate_space=space,
            data_dir=data_dir,
            **extra,
            # The brain's own settings (`confirmations`).
            **sc.get("config", {}),
        ),
        ws,
    )
    if sc.get("acts"):
        s.scripted_ok = lambda *_: True
    if "owner_proof" in sc:
        # The client proved the owner token of the app that started the
        # brain; this is the brain's answer (Hub.websocket sets both).
        s.owner = True
        s.owner_proof = sc["owner_proof"]

    async def say(kind, /, **data):
        env = {
            "type": kind,
            "id": f"evt_c{len(sent)}",
            "session": s.id,
            "ts": 0.1,
            "data": data,
        }
        if started:
            env["after_brain"] = len(ws.text)
        sent.append(env)
        try:
            await s.receive(json.dumps(env))
        except (ValueError, TypeError, KeyError, AttributeError) as exc:
            # As freefall/server/__init__.py answers an event the session refuses.
            if type(exc).__name__ == "DryRunOnly":
                await s.emit("error", code="dry_run_only", message=str(exc))
                return
            if type(exc).__name__ == "MissingKey":
                raise
            await s.emit(
                "error", code="bad_event", message="Invalid event or busy session"
            )

    create = dict(SPEC["$defs"]["SessionCreate"]["examples"][0]) | sc.get("create", {})
    sent.append({"type": "session.create", "data": create})
    await s.create(create)
    frame = jpeg(pattern=sc.get("frame") == "pattern")
    sent.append(
        {
            "binary": {
                "kind": 1,
                "ts": 0.5,
                "seq": 17,
                "jpeg_base64": base64.b64encode(frame).decode(),
            }
        }
    )
    s.media(HEADER.pack(1, 0.5, 17) + frame)
    await say(
        "media.frame.meta",
        seq=17,
        width=128,
        height=96,
        display=1,
        scale=2.0,
        changed_rect=[],
    )
    await say(
        "client.state",
        **(
            {"held": [], "frontmost_app": None, "pointer": {"x": 10, "y": 10}}
            | sc.get("state", {})
        ),
    )
    for table in sc.get("elements", []):
        await say("ax.elements", **table)
    for ev in sc.get("draw_before", []):
        await say("draw.event", **ev)
    # The client's saved routines (`routines.set`), as Settings sends them.
    if "routines_set" in sc:
        await say("routines.set", **sc["routines_set"])
    # `input`: more fields of the task's input.text.append (the Run
    # button's routine_only, a History replay's replay).
    await say("input.text.append", text=sc["text"], **sc.get("input", {}))
    started = True
    if sc.get("refused"):
        # The brain refuses the text (a bad_event): no task runs.
        await asyncio.sleep(0.3)
    later = list(sc.get("then", []))
    # The user's task now running: the first one updated with the text sent
    # (an instant command that fails ends without going active first).
    want, current = sc["text"], None
    commands_seen = 0
    confirm_answers = list(sc.get("confirm_answers", []))
    later_frames = {}  # cmd_id -> a frame to send once its clock is reported
    next_seq = [18]

    async def new_frame(spec):
        # A later frame: other pixels (a grey a little darker each time) or
        # the same bytes as the first, then its metadata.
        seq = next_seq[0]
        next_seq[0] += 1
        if spec.get("kind", "changed") == "changed":
            img = Image.new("RGB", (128, 96), (250 - 8 * (seq - 17),) * 3)
            b = BytesIO()
            img.save(b, "JPEG")
            data = b.getvalue()
        else:
            data = frame
        ts = 1.0 + 0.1 * (seq - 17)
        sent.append(
            {
                "binary": {
                    "kind": 1,
                    "ts": ts,
                    "seq": seq,
                    "jpeg_base64": base64.b64encode(data).decode(),
                },
                "after_brain": len(ws.text),
            }
        )
        s.media(HEADER.pack(1, ts, seq) + data)
        meta = {"seq": seq, "width": 128, "height": 96, "display": 1, "scale": 2.0}
        for k in ("captured", "changed_rect", "windows"):
            if k in spec:
                meta[k] = spec[k]
        await say("media.frame.meta", **meta)

    async with asyncio.timeout(60):
        while not sc.get("refused"):
            ev = await ws.queue.get()
            d = ev["data"]
            if ev["type"] == "computer.commands":
                commands_seen += 1
                for de in sc.get("draw_events", {}).get(str(commands_seen), []):
                    await say("draw.event", **de)
                # Other client events while a line runs (a new client.state).
                for ce in sc.get("client_events", {}).get(str(commands_seen), []):
                    await say(ce["type"], **ce["data"])
                if (error := sc.get("fail", {}).get(str(commands_seen))) is not None:
                    await say(
                        "computer.command.results",
                        results=[
                            dict(cmd_id=c["cmd_id"], ok=False, at=1.0, error=error)
                            for c in d["cmds"]
                        ],
                    )
                    continue
                if sc.get("escape_at") == commands_seen:
                    await say(
                        "computer.input.nack", scope="escape", cmd_ids=[], released=[]
                    )
                    continue
                await say(
                    "computer.command.results",
                    results=[
                        dict(
                            cmd_id=c["cmd_id"],
                            ok=True,
                            at=1.0,
                            observed={"via": "dry-run", "planned": []}
                            | sc.get("observed", {}).get(str(commands_seen), {}),
                        )
                        for c in d["cmds"]
                    ],
                )
                if (
                    spec := sc.get("frames_after", {}).get(str(commands_seen))
                ) is not None:
                    if spec.get("later"):
                        later_frames[d["cmds"][0]["cmd_id"]] = spec
                    else:
                        await new_frame(spec)
            elif ev["type"] == "clock.report" and d["cmd_id"] in later_frames:
                await new_frame(later_frames.pop(d["cmd_id"]))
            elif ev["type"] == "confirm.request":
                approved = confirm_answers.pop(0) if confirm_answers else False
                await say(
                    "confirm.reply", confirm_id=d["confirm_id"], approved=approved
                )
            elif ev["type"] == "ax.query":
                await say("ax.result", query_id=d["query_id"], app=None, elements=[])
            # A run ends when the user's task leaves active; tasks the model
            # adds come and go meanwhile. Then the next text, if any.
            if ev["type"] == "task.updated" and current is None and d["title"] == want:
                current = d["task_id"]
            if (
                ev["type"] == "task.updated"
                and d["task_id"] == current
                and d["state"] in ("done", "stopped")
            ):
                if not later:
                    break
                want, current = later.pop(0), None
                # Let the brain finish the task (its label) before the next.
                await asyncio.sleep(0.3)
                await say("input.text.append", text=want)
    # Anything the brain sends right after the task ends (the label).
    await asyncio.sleep(0.3)
    while not ws.queue.empty():
        ws.queue.get_nowait()
    await s.close()
    if pointer_server is not None:
        pointer_server.close()
        await pointer_server.wait_closed()
    out = {
        "scenario": sc,
        "app_notes_file": notes_file,
        "client": sent,
        "brain": ws.text,
        "model_calls": list(CALLS),
        "decisions": list(DECISIONS),
    }
    (OUT / f"{sc['name']}.json").write_text(
        json.dumps(out, indent=1, ensure_ascii=False) + "\n"
    )
    states = [e["data"]["state"] for e in ws.text if e["type"] == "task.updated"]
    print(
        f"{sc['name']}: {len(sent)} client, {len(ws.text)} brain events, {len(CALLS)} model calls, states {states}"
    )


async def main():
    OUT.mkdir(parents=True, exist_ok=True)
    only = set(sys.argv[4].split(",")) if len(sys.argv) > 4 else None
    for sc in SCENARIOS:
        if only is None or sc["name"] in only:
            await record(sc)


asyncio.run(main())
