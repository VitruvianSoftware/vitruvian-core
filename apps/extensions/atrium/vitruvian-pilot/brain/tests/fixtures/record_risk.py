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

    /tmp/ff/bin/python -I record_risk.py risk_cases.json
"""

import asyncio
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
    ("openai", [(401, "application/json", "{}")], ["click 10 20"], CONTEXTS[:1]),
]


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
    server.shutdown()
    OUT.write_text(
        json.dumps({"local": local, "gate": gate}, indent=1, ensure_ascii=False) + "\n"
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
