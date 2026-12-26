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

"""Records what the pinned Python Freefall model adapters send and read.

For each case a local HTTP server stands in for the vendor: it records the
request (method, path, headers, JSON body) and answers with a canned reply.
The case then keeps what the adapter yielded (the text deltas) or the error
it raised. The Rust adapters are held to the same requests and results.

    uv venv /tmp/ff && uv pip install --python /tmp/ff/bin/python <freefall checkout> pillow
    /tmp/ff/bin/python -I record_providers.py provider_cases.json

No real vendor, key or network is used: every base URL is loopback.
"""

import asyncio
import base64
import json
import os
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
from pathlib import Path

from PIL import Image

from freefall import activity
from freefall.config import Config, check_base_url
from freefall.providers import get_provider
from freefall.redact import describe_error, error_text, redact_provider_text, redact_value
from freefall.types import Frame, Message

OUT = Path(sys.argv[1])
REQUESTS: list = []
REPLIES: list = []  # what the server answers next, in order


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_POST(self):
        length = int(self.headers.get("content-length") or 0)
        body = self.rfile.read(length)
        REQUESTS.append(
            {
                "method": "POST",
                "path": self.path,
                "headers": {k.lower(): v for k, v in self.headers.items()},
                "body": json.loads(body) if body else None,
            }
        )
        status, ctype, payload = REPLIES.pop(0)
        data = payload.encode()
        self.send_response(status)
        self.send_header("content-type", ctype)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *a):
        pass


def sse(*events, done=False):
    out = "".join(f"data: {json.dumps(e)}\n\n" for e in events)
    return out + ("data: [DONE]\n\n" if done else "")


def jpeg():
    b = BytesIO()
    Image.new("RGB", (16, 12), (200, 100, 50)).save(b, "JPEG")
    return b.getvalue()


CHAT_OK = sse(
    {"choices": [{"delta": {"role": "assistant", "content": ""}}]},
    {"choices": [{"delta": {"content": "click 10 "}}]},
    {"choices": [{"delta": {"content": '20\ndone "ok"\n'}}]},
    {"choices": [], "usage": {"prompt_tokens": 120, "completion_tokens": 9}},
    done=True,
)
CASES = [
    # (name, spec, base-url env vendor, key env, replies)
    (
        "openai_ok",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"type": "response.created"},
                    {"type": "response.output_text.delta", "delta": "click 10 "},
                    {"type": "response.output_text.delta", "delta": "20\n"},
                    {
                        "type": "response.completed",
                        "response": {
                            "usage": {"input_tokens": 120, "output_tokens": 9}
                        },
                    },
                ),
            )
        ],
    ),
    (
        "openai_http_401",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [
            (
                401,
                "application/json",
                json.dumps(
                    {
                        "error": {
                            "message": "Incorrect API key provided",
                            "type": "invalid_request_error",
                            "code": "invalid_api_key",
                        }
                    }
                ),
            )
        ],
    ),
    (
        "openai_failed_event",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"type": "response.output_text.delta", "delta": "click "},
                    {
                        "type": "response.failed",
                        "response": {
                            "error": {
                                "code": "server_error",
                                "message": "The model crashed",
                            }
                        },
                    },
                ),
            )
        ],
    ),
    (
        "openai_no_events",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [(200, "text/html", "<html>maintenance</html>")],
    ),
    (
        "anthropic_ok",
        "anthropic:claude-opus-5-5",
        "anthropic",
        "ANTHROPIC_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {
                        "type": "message_start",
                        "message": {"usage": {"input_tokens": 120}},
                    },
                    {
                        "type": "content_block_start",
                        "index": 0,
                        "content_block": {"type": "text", "text": ""},
                    },
                    {
                        "type": "content_block_delta",
                        "index": 0,
                        "delta": {"type": "text_delta", "text": "click 10 "},
                    },
                    {
                        "type": "content_block_delta",
                        "index": 0,
                        "delta": {"type": "text_delta", "text": "20\n"},
                    },
                    {"type": "content_block_stop", "index": 0},
                    {"type": "message_delta", "usage": {"output_tokens": 9}},
                    {"type": "message_stop"},
                ),
            )
        ],
    ),
    (
        "anthropic_error_event",
        "anthropic:claude-opus-5-5",
        "anthropic",
        "ANTHROPIC_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {
                        "type": "message_start",
                        "message": {"usage": {"input_tokens": 1}},
                    },
                    {
                        "type": "error",
                        "error": {"type": "overloaded_error", "message": "Overloaded"},
                    },
                ),
            )
        ],
    ),
    (
        "anthropic_cut_short",
        "anthropic:claude-opus-5-5",
        "anthropic",
        "ANTHROPIC_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {
                        "type": "content_block_delta",
                        "index": 0,
                        "delta": {"type": "text_delta", "text": "click"},
                    },
                ),
            )
        ],
    ),
    (
        "gemini_ok",
        "gemini:gemini-4-flash",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {
                        "candidates": [
                            {
                                "content": {
                                    "parts": [
                                        {"text": "thinking...", "thought": True},
                                        {"text": "click 10 "},
                                    ]
                                }
                            }
                        ]
                    },
                    {
                        "candidates": [{"content": {"parts": [{"text": "20\n"}]}}],
                        "usageMetadata": {
                            "promptTokenCount": 120,
                            "candidatesTokenCount": 9,
                        },
                    },
                ),
            )
        ],
    ),
    (
        "gemini_retry_without_thinking",
        "gemini:gemini-4-flash",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                400,
                "application/json",
                json.dumps(
                    {
                        "error": {
                            "code": 400,
                            "message": "thinking level not supported",
                            "status": "INVALID_ARGUMENT",
                        }
                    }
                ),
            ),
            (
                200,
                "text/event-stream",
                sse(
                    {"candidates": [{"content": {"parts": [{"text": 'done "ok"\n'}]}}]}
                ),
            ),
        ],
    ),
    (
        "gemini_2_flash_budget",
        "gemini:gemini-2.5-flash",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"candidates": [{"content": {"parts": [{"text": "move 1 1\n"}]}}]},
                ),
            )
        ],
    ),
    (
        "openrouter_ok",
        "openrouter:google/gemini-3.1-flash-lite",
        "openrouter",
        "OPENROUTER_API_KEY",
        [(200, "text/event-stream", CHAT_OK)],
    ),
    (
        "openrouter_error_event",
        "openrouter:qwen/qwen2.5-vl-72b-instruct",
        "openrouter",
        "OPENROUTER_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"error": {"message": "Provider returned error", "code": 502}},
                ),
            )
        ],
    ),
    (
        "deepseek_ok",
        "deepseek:deepseek-flash",
        "deepseek",
        "DEEPSEEK_API_KEY",
        [(200, "text/event-stream", CHAT_OK)],
    ),
    (
        "ollama_ok",
        "ollama:qwen3-vl:8b",
        "ollama",
        None,
        [(200, "text/event-stream", CHAT_OK)],
    ),
    (
        "lmstudio_ok",
        "lmstudio:qwen2.5-vl-7b",
        "lmstudio",
        None,
        [(200, "text/event-stream", CHAT_OK)],
    ),
    (
        "openai_key_echoed",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [
            (
                401,
                "application/json",
                json.dumps(
                    {
                        "error": {
                            "message": "Incorrect API key provided: test-key-openai. You can find your API key at https://platform.openai.com/account/api-keys.",
                            "type": "invalid_request_error",
                            "code": "invalid_api_key",
                        }
                    }
                ),
            )
        ],
    ),
    (
        "openai_bad_json",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [(200, "text/event-stream", "data: {not json\n\n")],
    ),
    (
        "openai_cut_short",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"type": "response.output_text.delta", "delta": "click 1 2"},
                ),
            )
        ],
    ),
    (
        "openai_done_marker",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"type": "response.output_text.delta", "delta": "wait 1\n"},
                    done=True,
                ),
            )
        ],
    ),
    ("anthropic_no_key", "claude:claude-opus-5-5", "anthropic", "-", []),
    (
        "anthropic_http_429",
        "anthropic:claude-opus-5-5",
        "anthropic",
        "ANTHROPIC_API_KEY",
        [
            (
                429,
                "application/json",
                json.dumps(
                    {
                        "type": "error",
                        "error": {
                            "type": "rate_limit_error",
                            "message": "Number of request tokens has exceeded your per-minute rate limit",
                        },
                    }
                ),
            )
        ],
    ),
    (
        "gemini_error_event",
        "google:gemini-3-flash",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {
                        "error": {
                            "code": 429,
                            "status": "RESOURCE_EXHAUSTED",
                            "message": "Quota exceeded for quota metric 'Generate Content API requests per minute'",
                        }
                    },
                ),
            )
        ],
    ),
    (
        "gemini_models_prefix",
        "gemini:models/gemini-3-flash",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"candidates": [{"content": {"parts": [{"text": "wait 1\n"}]}}]},
                ),
            )
        ],
    ),
    (
        "gemini_38_flash",
        "gemini:gemini-3.8-flash",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"candidates": [{"content": {"parts": [{"text": "wait 1\n"}]}}]},
                ),
            )
        ],
    ),
    (
        "gemini_pro_no_thinking",
        "gemini:gemini-2.5-pro",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"candidates": [{"content": {"parts": [{"text": "wait 1\n"}]}}]},
                ),
            )
        ],
    ),
    (
        "gemini_400_twice",
        "gemini:gemini-4-flash",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                400,
                "application/json",
                json.dumps(
                    {
                        "error": {
                            "code": 400,
                            "message": "bad thinking",
                            "status": "INVALID_ARGUMENT",
                        }
                    }
                ),
            ),
            (
                400,
                "application/json",
                json.dumps(
                    {
                        "error": {
                            "code": 400,
                            "message": "still bad",
                            "status": "INVALID_ARGUMENT",
                        }
                    }
                ),
            ),
        ],
    ),
    ("gemini_no_key", "gemini:gemini-4-flash", "gemini", "-", []),
    (
        "openrouter_no_key",
        "openrouter:google/gemini-3.1-flash-lite",
        "openrouter",
        "-",
        [],
    ),
    (
        "openrouter_qwen3_space",
        "openrouter:qwen/qwen3-vl-235b-a22b-instruct",
        "openrouter",
        "OPENROUTER_API_KEY",
        [(200, "text/event-stream", CHAT_OK)],
    ),
    (
        "openrouter_long_token_error",
        "openrouter:google/gemini-3.1-flash-lite",
        "openrouter",
        "OPENROUTER_API_KEY",
        [
            (
                403,
                "application/json",
                json.dumps(
                    {
                        "error": {
                            "message": "Key sk-or-v1-9f8e7d6c5b4a39281706f5e4d3c2b1a0 is disabled; request id req_abc123XYZ",
                            "code": 403,
                        }
                    }
                ),
            )
        ],
    ),
    (
        "compatible_split_json",
        "vllm:qwen2.5-vl-7b",
        "vllm",
        None,
        [
            (
                200,
                "text/event-stream",
                'data: {"choices": [{"delta":\ndata: {"content": "click 3 4\\n"}}]}\n\ndata: [DONE]\n\n',
            )
        ],
    ),
    (
        "compatible_no_separator",
        "openai-compatible:my-model",
        "openai-compatible",
        "OPENAI_COMPATIBLE_API_KEY",
        [
            (
                200,
                "text/event-stream",
                'data: {"choices": [{"delta": {"content": "click 5 "}}]}\ndata: {"choices": [{"delta": {"content": "6\\n"}}]}\n',
            )
        ],
    ),
    (
        "compatible_http_500",
        "openai-compatible:my-model",
        "openai-compatible",
        "OPENAI_COMPATIBLE_API_KEY",
        [(500, "application/json", json.dumps({"error": "upstream exploded"}))],
    ),
    (
        "anthropic_claude_4_budget",
        "anthropic:claude-sonnet-4-20250514",
        "anthropic",
        "ANTHROPIC_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "wait 1\n"}},
                    {"type": "message_stop"},
                ),
            )
        ],
    ),
    (
        "anthropic_claude_next_budget",
        "anthropic:claude-next",
        "anthropic",
        "ANTHROPIC_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "wait 1\n"}},
                    {"type": "message_stop"},
                ),
            )
        ],
    ),
    (
        "compatible_kimi_temp",
        "openai-compatible:kimi-k2.5",
        "openai-compatible",
        "OPENAI_COMPATIBLE_API_KEY",
        [(200, "text/event-stream", CHAT_OK)],
    ),
    (
        "openrouter_kimi_temp",
        "openrouter:moonshotai/kimi-k2.5",
        "openrouter",
        "OPENROUTER_API_KEY",
        [(200, "text/event-stream", CHAT_OK)],
    ),
    (
        "openrouter_reported_cost",
        "openrouter:google/gemini-3.1-flash-lite",
        "openrouter",
        "OPENROUTER_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"choices": [{"delta": {"content": "wait 1\n"}}]},
                    {"choices": [], "usage": {"prompt_tokens": 100, "completion_tokens": 10, "cost": 0.000412}},
                    done=True,
                ),
            )
        ],
    ),
    (
        "openrouter_zero_cost",
        "openrouter:google/gemini-3.1-flash-lite",
        "openrouter",
        "OPENROUTER_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"choices": [{"delta": {"content": "wait 1\n"}}]},
                    {"choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 1, "cost": 0}},
                    done=True,
                ),
            )
        ],
    ),
    (
        "openrouter_negative_cost",
        "openrouter:google/gemini-3.1-flash-lite",
        "openrouter",
        "OPENROUTER_API_KEY",
        [
            (
                200,
                "text/event-stream",
                sse(
                    {"choices": [{"delta": {"content": "wait 1\n"}}]},
                    {"choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 1, "cost": -1}},
                    done=True,
                ),
            )
        ],
    ),
    (
        "gemini_non_thinking_400_no_retry",
        "gemini:gemini-4-flash",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                400,
                "application/json",
                json.dumps({"error": {"code": 400, "message": "API key not valid.", "status": "INVALID_ARGUMENT"}}),
            )
        ],
    ),
    (
        "gemini_generic_invalid_argument_retries",
        "gemini:gemini-4-flash",
        "gemini",
        "GEMINI_API_KEY",
        [
            (
                400,
                "application/json",
                json.dumps({"error": {"code": 400, "message": "Request contains an invalid argument.", "status": "INVALID_ARGUMENT"}}),
            ),
            (
                200,
                "text/event-stream",
                sse({"candidates": [{"content": {"parts": [{"text": "wait 1\n"}]}}]}),
            ),
        ],
    ),
    (
        "openai_event_no_type",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [(200, "text/event-stream", "data: {}\n\n")],
    ),
    (
        "openai_event_array",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [(200, "text/event-stream", "data: []\n\n")],
    ),
    (
        "openai_delta_missing",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [(200, "text/event-stream", 'data: {"type": "response.output_text.delta"}\n\n')],
    ),
    (
        "openai_completed_bad_response",
        "openai:gpt-6-luna",
        "openai",
        "OPENAI_API_KEY",
        [(200, "text/event-stream", 'data: {"type": "response.completed", "response": []}\n\n')],
    ),
]


async def run_case(name, spec, vendor, key_env, replies, port, image):
    REQUESTS.clear()
    REPLIES[:] = list(replies)
    for env in [
        k for k in os.environ if k.endswith("_API_KEY") or k.endswith("_BASE_URL")
    ]:
        del os.environ[env]
    os.environ[f"FREEFALL_{vendor.upper().replace('-', '_')}_BASE_URL"] = (
        f"http://127.0.0.1:{port}/v1"
    )
    if key_env and key_env != "-":
        os.environ[key_env] = f"test-key-{vendor}"
    p = get_provider(spec, Config())
    messages = [
        Message("system", "SYSTEM PROMPT"),
        Message("user", "Task: click the button\nTurn 1 of 6."),
    ]
    frame = Frame(jpeg=image, width=16, height=12, t=0.0, seq=17)
    deltas, error = [], None
    try:
        async for d in p.stream(messages, images=[frame], max_tokens=600):
            deltas.append(str(d))
    except Exception as exc:  # the adapter's own error, as the brain shows it
        error = error_text(exc)
    timing = p.timing
    return {
        "name": name,
        "spec": spec,
        "vendor": vendor,
        "key_env": key_env,
        "provider_name": p.name,
        "coordinate_space": getattr(p, "coordinate_space", "pixels"),
        "replies": [{"status": s, "content_type": c, "body": b} for s, c, b in replies],
        "requests": list(REQUESTS),
        "deltas": deltas,
        "error": error,
        "input_tokens": timing.input_tokens,
        "output_tokens": timing.output_tokens,
        "cost_usd": getattr(timing, "cost_usd", None),
    }


SPEC_ERRORS = [
    "foo:bar",
    "openai",
    "openai:",
    "vercel:openai/gpt-6",
    "openai-realtime:gpt-6",
    "gemini-live:x",
    "codex:",
]
BASE_URL_CHECKS = [
    "https://api.example.com/v1",
    "http://127.0.0.1:9/v1",
    "http://localhost:11434/v1",
    "http://[::1]:8000/v1",
    "http://example.com/v1",
    "https://user:pw@example.com/v1",
    "ftp://example.com",
    "not a url",
    "https://:443/x",
    "http://LOCALHOST./v1",
    "http://192.168.1.5:8000/v1",
]
REDACT = [
    "plain words and a model id google/gemini-3.1-flash-lite-preview",
    "HTTP 401 from api.openai.com: Incorrect API key provided: sk-proj-abcdEFGH1234ijklMNOP5678 (invalid_api_key)",
    "Authorization: Bearer abcdef1234567890 was refused",
    "authorization=Token deadbeefcafe1234 rejected",
    "header x-api-key: zyxw9876vuts5432 bad",
    "GET https://generativelanguage.googleapis.com/v1beta/models/x:streamGenerateContent?alt=sse&key=AIzaSyA1234567890abcdefghijklmnopqrstu failed",
    "AIzaSyA1234567890abcdefghijklmnopqrstu",
    "proxy http://bob:s3cr3tpass@proxy.local:3128 refused",
    "token eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.c2lnbmF0dXJlMTIz leaked",
    "request id req_011CQ2abcDEF345ghiJKL678 for support",
    "cf-ray 8f1a2b3c4d5e6f70-CDG and trace id 4bf92f3577b34da6a3ce929d0e0e4736",
    "masked gsk_ab12****************wxyz key",
    "AccountKey=Zm9vYmFyYmF6cXV4MTIzNDU2Nzg5MGFiY2RlZg== in a connection string",
    "an aws secret wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY here",
    "a uuid 123e4567-e89b-12d3-a456-426614174000 and date 2026-12-16T21:50:00Z",
    "path /v1beta/models/gemini-2.5-flash:streamGenerateContent stays",
    "xoxb-1234567890-abcdefghij slack token",
    "vck_abcdefghijklmnop1234 vercel",
    "test-key-openai echoed",
    "error at https://api.example.com/v1/chat/completions?x=1 (see https://docs.example.com/errors#429).",
    "  many   spaces\nand\tnewlines  ",
    "Signature=abcdef0123456789abcdef in sigv4",
    "",
]


async def main():
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    port = server.server_address[1]
    image = jpeg()
    cases = [await run_case(*c, port, image) for c in CASES]
    server.shutdown()
    for env in [
        k for k in os.environ if k.endswith("_API_KEY") or k.endswith("_BASE_URL")
    ]:
        del os.environ[env]
    specs = []
    for spec in SPEC_ERRORS:
        try:
            get_provider(spec, Config())
            specs.append({"spec": spec, "error": None})
        except Exception as exc:
            specs.append({"spec": spec, "error": f"{type(exc).__name__}: {exc}"})
    urls = []
    for url in BASE_URL_CHECKS:
        try:
            check_base_url("openai", url)
            urls.append({"url": url, "error": None})
        except ValueError as exc:
            urls.append({"url": url, "error": str(exc)})
    os.environ["OPENAI_API_KEY"] = "test-key-openai"
    pasted = " AQ." + "Zq7" * 16 + "\r\n"
    key_plain = pasted.strip()
    os.environ["GEMINI_API_KEY"] = pasted
    redact = [
        {
            "text": t,
            "provider_text": redact_provider_text(t),
            "error_text": error_text(RuntimeError(t)),
        }
        for t in REDACT
        + [
            f"Illegal header value {pasted.encode()!r}",
            f"lowercase {key_plain.lower()} echoed",
            f"cut head {key_plain[:16]}...",
            f"cut tail ...{key_plain[-16:]}",
        ]
    ]
    redact_env = {
        "OPENAI_API_KEY": "test-key-openai",
        "GEMINI_API_KEY": pasted,
    }
    describe_cases = [
        {
            "type": "RuntimeError",
            "msg": "x" * 270 + key_plain,
            "limit": 300,
            "with_type": True,
            "out": describe_error(RuntimeError("x" * 270 + key_plain), 300, with_type=True),
        },
        {
            "type": "ValueError",
            "msg": "plain",
            "limit": 300,
            "with_type": False,
            "out": describe_error(ValueError("plain"), 300, with_type=False),
        },
    ]
    redact_value_cases = [
        {
            "value": {"error": f"echoed {key_plain}", "nested": {"why": [key_plain, 42]}},
            "out": redact_value({"error": f"echoed {key_plain}", "nested": {"why": [key_plain, 42]}}),
        }
    ]
    from types import SimpleNamespace
    activity_cases = []
    for source, name, inp, outp, cost_val, images, tid, turn, cmds in [
        ("planner", "openrouter:google/gemini-3.1-flash-lite", 10, 2, 0.0021, 1, "7", 1, ["c_1"]),
        ("planner", "openrouter:google/gemini-3.1-flash-lite", 10, 2, 0, 1, None, None, []),
        ("planner", "ollama:qwen2.5vl:7b", 10, 2, None, 1, None, 2, []),
        ("decider", "lmstudio:qwen2.5-vl-7b", 10, 2, None, 0, None, None, []),
        ("helper", "fake:scripted", 0, 0, None, 0, None, None, []),
        ("planner", "chatgpt:default", 5, 1, None, 1, "t", 1, []),
        ("planner", "anthropic:claude-sonnet-5-6", 10, 2, None, 1, None, None, []),
        ("planner", "openai:gpt-5.5", 10, 2, -1, 1, None, None, []),
        ("planner", "openrouter:" + "x" * 300, None, None, None, 2, "7", 3, ["c" * 100]),
    ]:
        t = SimpleNamespace(input_tokens=inp, output_tokens=outp, cost_usd=cost_val)
        activity_cases.append(
            {
                "source": source,
                "provider_name": name,
                "input_tokens": inp,
                "output_tokens": outp,
                "cost_usd": cost_val,
                "images": images,
                "task_id": tid,
                "turn": turn,
                "cmd_ids": cmds,
                "out": activity.model_call(
                    source=source,
                    provider_name=name,
                    timing=t,
                    images=images,
                    task_id=tid,
                    turn=turn,
                    cmd_ids=cmds,
                ),
            }
        )
    OUT.write_text(
        json.dumps(
            {
                "image_jpeg_base64": base64.b64encode(image).decode(),
                "cases": cases,
                "spec_errors": specs,
                "base_urls": urls,
                "redact_env": redact_env,
                "redact": redact,
                "describe_error": describe_cases,
                "redact_value": redact_value_cases,
                "activity": activity_cases,
            },
            indent=1,
            ensure_ascii=False,
        )
        + "\n"
    )
    for c in cases:
        print(
            f"{c['name']}: {len(c['requests'])} request(s), text {''.join(c['deltas'])!r}, error {c['error']!r}"
        )


asyncio.run(main())
