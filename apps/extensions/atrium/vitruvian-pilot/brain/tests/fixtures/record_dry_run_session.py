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

"""Records what the pinned Python Freefall brain emits for one fake dry-run session.

The Rust brain's parity test (brain/tests/dry_run_parity.rs) replays the client
side of this recording and must emit the same events. Run it with the upstream
brain at the commit in UPSTREAM.md installed in a scratch virtualenv:

    uv venv /tmp/ff && uv pip install --python /tmp/ff/bin/python <freefall checkout> pillow
    /tmp/ff/bin/python -I record_dry_run_session.py <checkout>/protocol/freefall-protocol.v1.json dry_run_session.json

It is the one Python file here: the reference is the Python brain itself.
"""

import asyncio, base64, json, sys
from io import BytesIO
from pathlib import Path
from PIL import Image
from freefall.config import Config
from freefall.server.session import HEADER, Session

SPEC = json.loads(Path(sys.argv[1]).read_text())
OUT = Path(sys.argv[2])


class FakeWS:
    def __init__(self):
        self.text = []
        self.queue = asyncio.Queue()

    async def send(self, msg):
        if isinstance(msg, str):
            ev = json.loads(msg)
            self.text.append(ev)
            await self.queue.put(ev)


def jpeg(w=128, h=96):
    b = BytesIO()
    Image.new("RGB", (w, h), "white").save(b, "JPEG")
    return b.getvalue()


async def main():
    ws = FakeWS()
    sent = []
    s = Session(Config(provider="fake:demo", decider="fake", stt="fake:search"), ws)

    async def say(kind, **data):
        env = {
            "type": kind,
            "id": f"evt_c{len(sent)}",
            "session": s.id,
            "ts": 0.1,
            "data": data,
        }
        sent.append(env)
        await s.receive(json.dumps(env))

    create = SPEC["$defs"]["SessionCreate"]["examples"][0]
    sent.append({"type": "session.create", "data": create})
    await s.create(create)
    frame = jpeg()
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
    await say("client.state", held=[], frontmost_app=None, pointer={"x": 10, "y": 10})
    await say("input.text.append", text="show me a dry run")
    async with asyncio.timeout(20):
        while True:
            ev = await ws.queue.get()
            d = ev["data"]
            if ev["type"] == "computer.commands":
                await say(
                    "computer.command.results",
                    results=[
                        dict(
                            cmd_id=c["cmd_id"],
                            ok=True,
                            at=1.0,
                            observed={"via": "dry-run", "planned": []},
                        )
                        for c in d["cmds"]
                    ],
                )
            elif ev["type"] == "confirm.request":
                await say("confirm.reply", confirm_id=d["confirm_id"], approved=False)
            elif ev["type"] == "ax.query":
                await say("ax.result", query_id=d["query_id"], app=None, elements=[])
            if ev["type"] == "task.updated" and d["state"] in ("done", "stopped"):
                break
    await s.close()
    OUT.write_text(
        json.dumps({"client": sent, "brain": ws.text}, indent=1, ensure_ascii=False)
    )
    print(len(sent), "client events,", len(ws.text), "brain events")


asyncio.run(main())
