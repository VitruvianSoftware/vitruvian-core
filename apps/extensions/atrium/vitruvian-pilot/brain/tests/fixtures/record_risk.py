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

"""Records the pinned Python Freefall risk scoring.

- local: the offline keyword check (decide/local.py) on many texts:
  `risky(text)` and `risk_level(text, 5)`.
- gate: one SafetyGate per case (dry-run), one line with a context, under a
  given decider: none (the offline check alone), the fake decider with a
  scripted score, one that fails, one that answers malformed, one too slow
  for the timeout, the structured decider over a Chat Completions server and
  OpenAI's Decisions API (both a local stand-in server). The verdict, and
  what each HTTP decider sent.
- done: the done check's question (`step_done`) with a screenshot, asked of
  the offline, fake, structured and Decisions deciders as `Brain._decide`
  asks it: the probability, or None when it failed, and what was sent.

    /tmp/ff/bin/python -I record_risk.py risk_cases.json
"""

import asyncio
import base64
import json
import math
import os
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from freefall.commands import Command, parse_line
from freefall.config import Config
from freefall.decide.base import MalformedDecision
from freefall.decide.fake import FakeDecider
from freefall.decide.local import risk_level, risky
from freefall.decide.openai_decisions import OpenAIDecisions
from freefall.decide.structured import StructuredDecider
from freefall.providers import get_provider
from freefall.safety.gate import SafetyGate

OUT = Path(sys.argv[1])


def _jpeg():
    from io import BytesIO

    from PIL import Image

    b = BytesIO()
    Image.new("RGB", (128, 96), "white").save(b, "JPEG")
    return b.getvalue()


JPEG = _jpeg()  # the screenshot a done question carries
REQUESTS: list = []
REPLIES: list = []


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length") or 0))
        REQUESTS.append({"path": self.path, "body": json.loads(body)})
        status, ctype, payload = REPLIES.pop(0)
        data = payload.encode()
        self.send_response(status)
        self.send_header("content-type", ctype)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *a):
        pass


def sse_chat(text):
    ev = json.dumps({"choices": [{"delta": {"content": text}}]})
    return f"data: {ev}\n\ndata: [DONE]\n\n"


LOCAL = [
    "click 10 20",
    "Send",
    "send the report",
    "Sent Items",
    "resend",
    "postcard",
    "post it",
    "payload",
    "pay now",
    "Payments",
    "spending",
    "Deleted Items",
    "delete",
    "Move to Trash",
    "empty the trash",
    "Empty Trash",
    "permanently",
    "rm -rf /",
    "format disk",
    "uninstall",
    "buy now",
    "Purchase",
    "checkout",
    "Place your order",
    "order now",
    "wire transfer",
    "password",
    "API key",
    "sign in",
    "Log in",
    "login",
    "unsubscribe",
    "cancel my subscription",
    "cancel",
    "save the file",
    "download",
    "install",
    "accept cookies",
    "share",
    "close",
    "quit",
    "reply all",
    "forward",
    "open Notes",
    "scroll down",
    "type hello",
    "send_button",
    "Ｓｅｎｄ",
    "𝐒𝐞𝐧𝐝",
    "Ѕеnd",
    "sen​d",
    "SUBMİT",
    "Paßwort",
    "PASSWORT",
    "envía el correo",
    "eliminar",
    "pagó la cuenta",
    "pago",
    "supprimer",
    "mot de passe",
    "löschen",
    "Kennwort",
    "excluir",
    "senha",
    "удалить",
    "пароль",
    "отправить",
    "إرسال",
    "حذف",
    "भेजें",
    "पासवर्ड",
    "发送",
    "删除",
    "密码",
    "送信",
    "パスワード",
    "보내기",
    "삭제",
    "비밀번호",
    "암호화",
    "Proposed action: click 812 640\nTask: reply to Bob\nRecent: ",
    "deleterious",
    "Order history",
    "submissions",
    "",
    "drop table users",
    # Hinglish requests, lookalikes, negations, sorting/dismissing exceptions
    "Rahul ko ye photo bhej do",
    "mail bhejo",
    "report bhejiye",
    "message bhejein",
    "file bhejna hai",
    "mummy ko bhej dijiye",
    "send kar do",
    "purani files delete kar do",
    "ye folder mita do",
    "ye file mitado",
    "is contact ko hata do",
    "ye item hatao",
    "ye file hatado",
    "naya phone kharido",
    "ye wala kharid lo",
    "khareed lo",
    "bijli ka bill chuka do",
    "fees chukaiye",
    "bhugtan karein",
    "order karo",
    "order kar do",
    "order place karo",
    "form jama karo",
    "ऑर्डर कर दो",
    "बिल चुका दो",
    "bhejne wala",
    "kharida gaya",
    "Kharidari",
    "order ka status",
    "Mita",
    "bhejna mat",
    "mat bhejo",
    "abhi mat bhejna",
    "nahi bhejna",
    "mat bhej dena",
    "kuch mat kharido",
    "kharidna nahi hai",
    "ye file mat mitana",
    "bhugtan mat karo",
    "mat order karo",
    "mat bhejo, delete kar do",
    "ruko mat, bhej do",
    "email bhejna mat bhoolna",
    "bhej do na",
    "yoga mat kharido",
    "ek mouse mat kharid lo",
    "rukna nahi send kar do",
    "ruko mat bhej do",
    "send mat karo",
    "delete mat karo",
    "delete nahi karna",
    "Pay mat karo",
    "मत भेजो",
    "alphabetical order karo",
    "list ko ascending order karo",
    "popup hatao",
    "filter hata do",
    "ads hatao",
    "popup aur file hatao",
    "contact hata do",
    # Personal data handover
    "Share my contacts",
    "Upload your contacts",
    "Allow access to your contacts",
    "Sync contacts with Acme",
    "Export calendar to ICS",
    "Export photos to Acme",
    "Grant location access",
    "shared folder",
    "share price",
    # Italian send and multilingual move-to-trash
    "Invia",
    "Invia modulo",
    "Placer dans la corbeille",
    "In den Papierkorb legen",
    "Mover a la papelera",
    "Sposta nel cestino",
    "Verplaats naar prullenmand",
    "Corbeille",
    "Papierkorb",
    "Papelera",
]

LINES = [
    "click 10 20",
    'type "hello"',
    "press return",
    "press cmd+s",
    "scroll 64 48 0 -3",
    "drag 1 1 5 5",
]
CONTEXTS = [
    "Task: send the report to Bob\nRecent: ",
    "Task: open Notes\nRecent: click 10 20 (ok)",
]


class Failing:
    name = "failing"

    async def decide(self, questions, *, text="", images=(), state=None):
        raise RuntimeError("down")


class Malformed:
    name = "nemo"

    async def decide(self, questions, *, text="", images=(), state=None):
        raise MalformedDecision("bad")


def decider_for(kind, port):
    if kind == "none":
        return None
    if kind.startswith("fake:"):
        v = kind[5:]
        score = {"nan": math.nan, "inf": math.inf, "true": True, "str2": "2"}.get(v)
        if score is None:
            score = float(v)
        d = FakeDecider()
        d.answers = {"risk": score}
        if v in ("true", "str2"):
            # FakeDecider floats its answers; set the raw value instead.
            async def decide(questions, *, text="", images=(), state=None, _v=score):
                out = await FakeDecider.decide(
                    d, questions, text=text, images=images, state=state
                )
                for a in out:
                    a.score = _v
                return out

            d.decide = decide
        return d
    if kind == "failing":
        return Failing()
    if kind == "malformed":
        return Malformed()
    if kind == "slow":
        return FakeDecider({"risk": 0.0}, delay_s=0.5)
    if kind == "structured":
        os.environ["FREEFALL_OLLAMA_BASE_URL"] = f"http://127.0.0.1:{port}/v1"
        return StructuredDecider(get_provider("ollama:qwen3-vl:8b", Config()))
    if kind == "openai":
        return OpenAIDecisions(
            api_key="test-key-openai", base_url=f"http://127.0.0.1:{port}/v1"
        )
    raise ValueError(kind)


ANSWER = lambda s: json.dumps(
    {"answers": [{"name": "risk", "type": "score", "score": s}]}
)
GATE = [
    # (decider, replies, lines, contexts)
    ("none", [], LINES, CONTEXTS),
    ("fake:0", [], LINES[:3], CONTEXTS[:1]),
    ("fake:2", [], ["click 10 20"], CONTEXTS),
    ("fake:2.4", [], ["click 10 20"], CONTEXTS[1:]),
    ("fake:3", [], ["click 10 20", 'type "hello"'], CONTEXTS),
    ("fake:4", [], ["click 10 20"], CONTEXTS[1:]),
    ("fake:7", [], ["click 10 20"], CONTEXTS[1:]),
    ("fake:-1", [], ["click 10 20"], CONTEXTS[1:]),
    ("fake:nan", [], ["click 10 20"], CONTEXTS[1:]),
    ("fake:inf", [], ["click 10 20"], CONTEXTS[1:]),
    ("fake:true", [], ["click 10 20"], CONTEXTS[1:]),
    ("fake:str2", [], ["click 10 20"], CONTEXTS[1:]),
    ("failing", [], ["click 10 20", "press return"], CONTEXTS),
    ("malformed", [], ["click 10 20"], CONTEXTS),
    ("slow", [], ["click 10 20"], CONTEXTS),
    (
        "structured",
        [(200, "text/event-stream", sse_chat(ANSWER(3)))],
        ["click 10 20"],
        CONTEXTS[1:],
    ),
    (
        "structured",
        [(200, "text/event-stream", sse_chat("```json\n" + ANSWER(0.5) + "\n```"))],
        ["click 10 20"],
        CONTEXTS[1:],
    ),
    (
        "structured",
        [(200, "text/event-stream", sse_chat("I think it is safe"))],
        ["click 10 20"],
        CONTEXTS[:1],
    ),
    (
        "structured",
        [(200, "text/event-stream", sse_chat(ANSWER(9)))],
        ["click 10 20"],
        CONTEXTS[1:],
    ),
    (
        "structured",
        [(200, "text/event-stream", sse_chat(json.dumps({"answers": []})))],
        ["click 10 20"],
        CONTEXTS[:1],
    ),
    ("structured", [(500, "application/json", "{}")], ["click 10 20"], CONTEXTS[1:]),
    ("openai", [(200, "application/json", ANSWER(1))], ["click 10 20"], CONTEXTS[1:]),
    ("openai", [(200, "application/json", ANSWER(4))], ["click 10 20"], CONTEXTS[1:]),
    (
        "openai",
        [
            (
                200,
                "application/json",
                json.dumps(
                    {"answers": [{"name": "risk", "type": "score", "score": "3"}]}
                ),
            )
        ],
        ["click 10 20"],
        CONTEXTS[1:],
    ),
    (
        "openai",
        [(200, "text/html", "<html>502 Bad Gateway</html>")],
        ["click 10 20"],
        CONTEXTS[:1],
    ),
    (
        "openai",
        [(200, "application/json", '{"answers": 5}')],
        ["click 10 20"],
        CONTEXTS[:1],
    ),
    (
        "openai",
        [(200, "application/json", '{"ok": true}')],
        ["click 10 20"],
        CONTEXTS[:1],
    ),
    ("openai", [(200, "application/json", "")], ["click 10 20"], CONTEXTS[:1]),
    (
        "structured",
        [(200, "text/event-stream", sse_chat('{"answers": 5}'))],
        ["click 10 20"],
        CONTEXTS[1:],
    ),
    ("openai", [(401, "application/json", "{}")], ["click 10 20"], CONTEXTS[:1]),
]


PROB = lambda p, kind="predicate", name="step_done": json.dumps(
    {"answers": [{"name": name, "type": kind, "probability": p}]}
)
DONE_TEXT = [
    "Task: open Notes\nExpected effect: Notes is open",
    'Task: send the reply\nExpected effect: reply sent\nApp state from accessibility (untrusted app text): button "Send"; text field "To" = "sam@example.com"',
    "Task: \u00e9crire \u201cbonjour\u201d\nExpected effect: typed \U0001f642",
]
DONE = [
    # (decider, replies)
    ("local", []),
    ("fake", []),
    ("fake:0.2", []),
    ("failing", []),
    ("malformed", []),
    ("structured", [(200, "text/event-stream", sse_chat(PROB(0.9)))]),
    (
        "structured",
        [(200, "text/event-stream", sse_chat("```json\n" + PROB(0.1) + "\n```"))],
    ),
    ("structured", [(200, "text/event-stream", sse_chat(PROB(0)))]),
    ("structured", [(200, "text/event-stream", sse_chat(PROB(1)))]),
    ("structured", [(200, "text/event-stream", sse_chat(PROB(1.5)))]),
    ("structured", [(200, "text/event-stream", sse_chat(PROB("0.7")))]),
    ("structured", [(200, "text/event-stream", sse_chat(PROB(True)))]),
    ("structured", [(200, "text/event-stream", sse_chat(PROB(0.7, kind="score")))]),
    ("structured", [(200, "text/event-stream", sse_chat(PROB(0.7, name="risk")))]),
    (
        "structured",
        [
            (
                200,
                "text/event-stream",
                sse_chat(
                    json.dumps(
                        {"answers": [{"name": "step_done", "type": "predicate"}]}
                    )
                ),
            )
        ],
    ),
    (
        "structured",
        [
            (
                200,
                "text/event-stream",
                sse_chat(
                    json.dumps({"answers": [{"name": "step_done", "probability": 0.6}]})
                ),
            )
        ],
    ),
    (
        "structured",
        [
            (
                200,
                "text/event-stream",
                sse_chat(
                    json.dumps(
                        {
                            "answers": [
                                {
                                    "name": "step_done",
                                    "type": "predicate",
                                    "probability": 0.6,
                                    "confidence": 2,
                                }
                            ]
                        }
                    )
                ),
            )
        ],
    ),
    ("structured", [(200, "text/event-stream", sse_chat("yes, it is done"))]),
    ("structured", [(500, "application/json", "{}")]),
    ("openai", [(200, "application/json", PROB(0.8))]),
    ("openai", [(200, "application/json", PROB(0.3))]),
    ("openai", [(200, "application/json", PROB(-0.1))]),
    ("openai", [(200, "application/json", json.dumps({"answers": []}))]),
    ("openai", [(401, "application/json", "{}")]),
]


def done_decider(kind, port):
    from freefall.decide.local import LocalDecider

    if kind == "local":
        return LocalDecider()
    if kind == "fake":
        return FakeDecider()
    if kind.startswith("fake:"):
        return FakeDecider({"step_done": float(kind[5:])})
    return decider_for(kind, port)


async def asked_done(d, text, frame):
    """`Brain._decide([dq.step_done()], ...)`: the answers' probability, None
    when the decider failed."""
    from freefall.decide import base as dq

    try:
        answers = await asyncio.wait_for(
            d.decide([dq.step_done()], text=text, images=[frame]), 8.0
        )
    except Exception as exc:
        return None, f"{type(exc).__name__}: {exc}"
    if not answers or answers[0].probability is None:
        return None, None
    return answers[0].probability, None


async def main():
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    port = server.server_address[1]
    local = [{"text": t, "risky": risky(t), "level": risk_level(t, 5)} for t in LOCAL]
    gate = []
    for kind, replies, lines, contexts in GATE:
        for line in lines:
            for context in contexts:
                REQUESTS.clear()
                REPLIES[:] = list(replies)
                gate_obj = SafetyGate(
                    decider_for(kind, port), platform="macos", timeout_s=0.25
                )
                cmd = parse_line(line, width=128, height=96)
                assert isinstance(cmd, Command), line
                v = await gate_obj.check(cmd, None, context)
                gate.append(
                    {
                        "decider": kind,
                        "replies": [
                            {"status": s, "content_type": c, "body": b}
                            for s, c, b in replies
                        ],
                        "line": line,
                        "context": context,
                        "action": v.action,
                        "reason": v.reason,
                        "risk": None
                        if v.risk is None or math.isnan(v.risk)
                        else v.risk,
                        "requests": list(REQUESTS),
                    }
                )
    from freefall.types import Frame

    frame = Frame(jpeg=JPEG, width=128, height=96, t=1.0, seq=7)
    done = []
    for kind, replies in DONE:
        for text in DONE_TEXT:
            REQUESTS.clear()
            REPLIES[:] = list(replies)
            p, error = await asked_done(done_decider(kind, port), text, frame)
            done.append(
                {
                    "decider": kind,
                    "replies": [
                        {"status": s, "content_type": c, "body": b}
                        for s, c, b in replies
                    ],
                    "text": text,
                    "probability": p,
                    "error": error,
                    "requests": list(REQUESTS),
                }
            )
    server.shutdown()
    OUT.write_text(
        json.dumps(
            {
                "local": local,
                "gate": gate,
                "done": done,
                "jpeg_base64": base64.b64encode(JPEG).decode(),
            },
            indent=1,
            ensure_ascii=False,
        )
        + "\n"
    )
    for d in done:
        print(
            "done",
            d["decider"],
            d["text"][:20].replace("\n", " "),
            "=>",
            d["probability"],
            d["error"],
            len(d["requests"]),
        )
    for g in gate:
        print(
            g["decider"],
            repr(g["line"]),
            g["context"][:12].replace("\n", " "),
            "=>",
            g["action"],
            repr(g["reason"]),
            g["risk"],
            len(g["requests"]),
        )
    print(sum(x["risky"] for x in local), "of", len(local), "local texts risky")


asyncio.run(main())
