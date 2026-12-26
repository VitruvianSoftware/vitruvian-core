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

"""Records the pinned Python Freefall acting lock and provider allow-list.

- egress: safety/egress.check(kind, spec, cfg) for provider, decider and
  live provider specs, under several configs (what the user chose, their
  allowed_* lists, base URLs on and off this computer): the spec it allows
  or the ValueError it raises.
- acting: safety/acting.acting() with HOME in a scratch folder: taking the
  lock, taking it again while it is held, taking it after it is let go, and
  a home where the lock folder cannot be made.

    /tmp/ff/bin/python -I record_egress.py egress_cases.json
"""

import json
import os
import sys
import tempfile
from pathlib import Path

from freefall.config import Config
from freefall.safety import acting as acting_mod
from freefall.safety import egress

OUT = Path(sys.argv[1])

CONFIGS = [
    {"name": "defaults", "cfg": {}, "env": {}},
    {
        "name": "user picks",
        "cfg": {
            "provider": "anthropic:claude-opus-5-5",
            "decider": "local",
            "live_provider": "gemini-live:gemini-4-live",
        },
        "env": {},
    },
    {
        "name": "allow lists",
        "cfg": {
            "provider": "anthropic:claude-opus-5-5",
            "decider": "openai:gpt-6-luna",
            "allowed_providers": ["openrouter", "gemini:gemini-4-flash", " "],
            "allowed_deciders": ["structured:openrouter:google/gemini-3.1-flash-lite"],
        },
        "env": {},
    },
    {
        "name": "star",
        "cfg": {"allowed_providers": ["*"], "allowed_deciders": ["*"]},
        "env": {},
    },
    {
        "name": "ollama remote",
        "cfg": {},
        "env": {
            "FREEFALL_OLLAMA_BASE_URL": "https://ollama.example.com/v1",
            "FREEFALL_VLLM_BASE_URL": "http://10.0.0.5:8000/v1",
            "FREEFALL_NEMOTRON_BASE_URL": "https://nemo.example.com/v1",
        },
    },
    {
        "name": "ollama loopback",
        "cfg": {},
        "env": {
            "FREEFALL_OLLAMA_BASE_URL": "http://[::1]:11434/v1",
            "FREEFALL_LMSTUDIO_BASE_URL": "http://localhost.:1234/v1",
        },
    },
    {
        "name": "ollama bare allowlist",
        "cfg": {
            "provider": "ollama:qwen2.5vl:7b",
            "decider": "local",
            "allowed_providers": ["ollama"],
            "allowed_deciders": ["ollama"],
        },
        "env": {},
    },
    {
        "name": "ollama cloud exact allowlist",
        "cfg": {
            "provider": "ollama:qwen2.5vl:7b",
            "decider": "local",
            "allowed_providers": ["ollama", "ollama:gemma4:cloud"],
            "allowed_deciders": ["ollama", "structured:ollama:gemma4:cloud"],
        },
        "env": {},
    },
]
SPECS = {
    "provider": [
        "anthropic:claude-opus-5-5",
        "anthropic",
        "anthropic:claude-sonnet-5-5",
        "openrouter:google/gemini-3.1-flash-lite",
        "openrouter",
        "gemini:gemini-4-flash",
        "gemini:gemini-4-pro",
        "fake",
        "fake:demo",
        "ollama:qwen3-vl:8b",
        "lmstudio:x",
        "vllm:x",
        "openai-compatible:x",
        "nemotron:x",
        "openai:gpt-6-luna",
        "  ollama:qwen3-vl  ",
        "",
        "   ",
        "x" * 257,
        7,
        None,
        "OLLAMA:x",
        "ollama:gemma4:cloud",
        "ollama:qwen3-vl:235b-cloud",
        "ollama:gpt-oss:120b-cloud",
    ],
    "decider": [
        "local",
        "heuristic",
        "none",
        "fake",
        "openai:gpt-6-luna",
        "openai",
        "structured:ollama:qwen3-vl:8b",
        "structured:openrouter:google/gemini-3.1-flash-lite",
        "structured:anthropic:claude-opus-5-5",
        "structured:ollama:gemma4:cloud",
        "structured",
        "structured:",
        "nemotron",
        "nemotron:x",
        "jev",
        "ollama:x",
        "ollama:gemma4:cloud",
        "LOCAL",
    ],
    "live provider": [
        "gemini-live:gemini-4-live",
        "gemini-live:gemini-4-flash-live",
        "openai-realtime:gpt-6-realtime",
        "fake",
        "ollama:x",
    ],
}


def main():
    egress_cases = []
    for c in CONFIGS:
        saved = dict(os.environ)
        for k in [k for k in os.environ if k.startswith("FREEFALL_")]:
            del os.environ[k]
        os.environ.update(c["env"])
        cfg = Config(**c["cfg"])
        for kind, specs in SPECS.items():
            for spec in specs:
                try:
                    out = {"ok": egress.check(kind, spec, cfg)}
                except ValueError as exc:
                    out = {"error": str(exc)}
                egress_cases.append(
                    {"config": c["name"], "kind": kind, "spec": spec} | out
                )
        c["resolved"] = {
            "provider": cfg.provider,
            "decider": cfg.decider,
            "live_provider": cfg.live_provider,
            "allowed_providers": cfg.allowed_providers,
            "allowed_deciders": cfg.allowed_deciders,
        }
        os.environ.clear()
        os.environ.update(saved)

    acting_cases = {}
    home = tempfile.mkdtemp()
    os.environ["HOME"] = home
    with acting_mod.acting():
        acting_cases["path"] = str(acting_mod.lock_path()).removeprefix(home)
        try:
            with acting_mod.acting():
                acting_cases["again_while_held"] = None
        except acting_mod.AgentActing as exc:
            acting_cases["again_while_held"] = [type(exc).__name__, str(exc)]
        mode = os.stat(acting_mod.lock_path()).st_mode & 0o777
        dmode = os.stat(acting_mod.lock_path().parent).st_mode & 0o777
        acting_cases["modes"] = [oct(dmode), oct(mode)]
    with acting_mod.acting():
        acting_cases["after_let_go"] = "taken"
    blocked = Path(tempfile.mkdtemp()) / "home-is-a-file"
    blocked.write_text("")
    os.environ["HOME"] = str(blocked)
    try:
        with acting_mod.acting():
            acting_cases["unwritable"] = None
    except acting_mod.AgentActing as exc:
        acting_cases["unwritable"] = [type(exc).__name__, str(exc)]
    screen_local_cases = [
        ({}, {}),
        ({"stt": "whisper-local"}, {}),
        ({"decider": "structured:ollama:qwen2.5vl:7b"}, {}),
        ({"allowed_providers": ["lmstudio"], "allowed_deciders": ["heuristic"]}, {}),
        ({"pointer": "off"}, {}),
        ({"pointer": "dexter:ws://127.0.0.1:8770/ws"}, {}),
        ({"provider": "openai:gpt-6-luna"}, {}),
        ({"provider": "chatgpt:default"}, {}),
        ({"decider": "openai:gpt-6-luna"}, {}),
        ({"decider": "structured:openai:gpt-6-luna"}, {}),
        ({"allowed_providers": ["openrouter"]}, {}),
        ({"allowed_deciders": ["*"]}, {}),
        ({}, {"FREEFALL_OLLAMA_BASE_URL": "http://gpu-box.lan:11434/v1"}),
        ({"provider": "ollama:gemma4:cloud"}, {}),
        ({"provider": "ollama:qwen3-vl:235b-cloud"}, {}),
        ({"provider": "ollama:Qwen3-VL:235B-Cloud"}, {}),
        ({"decider": "structured:ollama:gemma4:cloud"}, {}),
        ({"allowed_providers": ["ollama:gemma4:cloud"]}, {}),
        (
            {"provider": "openai-compatible:gemma4:cloud"},
            {"FREEFALL_OPENAI_COMPATIBLE_BASE_URL": "http://127.0.0.1:11434/v1"},
        ),
        ({"provider": "ollama:cloud-vl:7b"}, {}),
        ({"pointer": "dexter:wss://pointer.example.com/ws"}, {}),
        ({"pointer": "dexter"}, {}),
        ({"pointer": "someone-new"}, {}),
        ({"pointer": "dexter", "dexter_url": "ws://127.0.0.1:8770/ws"}, {}),
        ({"pointer": "dexter", "dexter_url": "wss://pointer.example.com/ws"}, {}),
        (
            {
                "pointer": "dexter:ws://pointer.lan:8770/ws",
                "dexter_allow_cleartext": True,
            },
            {},
        ),
        ({"allowed_providers": ["ollama", "openai:gpt-6-luna"]}, {}),
        ({"allowed_deciders": ["structured:openrouter"]}, {}),
        ({}, {"FREEFALL_LMSTUDIO_BASE_URL": "http://192.168.1.9:1234/v1"}),
    ]
    screen_local = []
    for kw, env in screen_local_cases:
        saved = dict(os.environ)
        for k in [k for k in os.environ if k.startswith("FREEFALL_")]:
            del os.environ[k]
        os.environ.update(env)
        c = Config(
            **{
                "provider": "ollama:qwen2.5vl:7b",
                "decider": "local",
                "stt": "openai:gpt-4o-mini-transcribe",
                **kw,
            }
        )
        screen_local.append(
            {
                "resolved": {
                    "provider": c.provider,
                    "decider": c.decider,
                    "live_provider": c.live_provider,
                    "allowed_providers": c.allowed_providers,
                    "allowed_deciders": c.allowed_deciders,
                    "pointer": c.pointer,
                    "dexter_url": c.dexter_url,
                    "dexter_allow_cleartext": c.dexter_allow_cleartext,
                },
                "env": env,
                "local": egress.screen_stays_local(c),
            }
        )
        os.environ.clear()
        os.environ.update(saved)

    OUT.write_text(
        json.dumps(
            {
                "configs": CONFIGS,
                "egress": egress_cases,
                "screen_local": screen_local,
                "acting": acting_cases,
            },
            indent=1,
        )
        + "\n"
    )
    print(json.dumps(acting_cases, indent=1))
    for e in egress_cases[:6] + egress_cases[-6:]:
        print(e)
    print(
        len(egress_cases),
        "egress cases;",
        sum("ok" in e for e in egress_cases),
        "allowed",
    )


main()
