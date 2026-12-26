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

"""Records upstream Freefall's Python answers for sends, settle, table_proof,
and first_press into brain/tests/fixtures/loop_pieces.json.

    /private/tmp/claude-501/s/266241787212/scratchpad/oracle1226/bin/python -I \
        record_loop_pieces.py loop_pieces.json
"""

import asyncio
import importlib.util
import json
import math
import os
import sys
from pathlib import Path
from types import SimpleNamespace

from freefall.brain import first_press as fp, loop, settle, table_proof as tp
from freefall.brain.loop import (
    Brain,
    _takes_text,
    is_message_field,
    is_search_field,
    norm_send,
    show_task,
)
from freefall.brain.settle import (
    ActOrWait,
    LocalJudge,
    Signals,
    StepPlan,
    View,
    churn_areas,
    changing_until,
    early_wait_rule,
    may_end_early,
    real_changes,
    settle_rule,
    wait_line_rule,
    wait_reason,
)
from freefall.capture.ring import shows_after
from freefall.commands import Command, parse_line
from freefall.decide.base import Answer
from freefall.elements import parse_table
from freefall.safety.gate import SEND_COMBOS, WINDOWS_SEND_COMBOS
from freefall.types import Frame


def parse_cmd(line, table=None):
    els = None
    if table is not None:
        els = parse_table(table)
    c = parse_line(line, width=1280, height=831, elements=els)
    if not isinstance(c, Command):
        raise ValueError(f"failed to parse {line!r}: {c}")
    return c


def make_stub_brain(ctx, state=None, hits=None, xdg_desktop=None):
    if xdg_desktop is None:
        os.environ.pop("XDG_CURRENT_DESKTOP", None)
    else:
        os.environ["XDG_CURRENT_DESKTOP"] = xdg_desktop
    b = object.__new__(Brain)
    b.cfg = SimpleNamespace(platform=ctx["platform"])
    b.notes_app = lambda: ctx.get("notes_app")
    b.frontmost_app = lambda: ctx.get("front_app")
    b._opened = ctx.get("opened")
    b.task = ctx.get("task", "")
    held = set(ctx.get("held", []))
    combos = SEND_COMBOS if ctx["platform"] == "macos" else WINDOWS_SEND_COMBOS
    b.gate = SimpleNamespace(held=held, send_combos=combos)
    b._focused = lambda: list(ctx.get("focused_now", []))
    b._gate_hits = lambda x, y: list(hits) if hits is not None else []
    state = state or {}
    b._typed = state.get("typed", "")
    b._typed_since_click = state.get("typed_since_click", "")
    b._in_opener = state.get("in_opener", "")
    b._sent = [(t, tuple(k)) for t, k in state.get("sent", [])]
    b._turn_no = state.get("turn", 1)
    b.print = lambda msg: None
    return b


def record_sends():
    show_tasks = [
        "Can you show me where the Gmail icon is? Circle it.",
        "show me the settings button",
        "show hidden files",
        "mark all as read",
        "mark it as done",
        "mark the Save button",
        "marca todo como leído",
        "markiere die Datei als gelesen",
        "markiere den Knopf",
        "how do I skip the ad",
        "find the skip button and press it",
        "tell it to skip",
        "où est l'icône Gmail ?",
        "¿dónde está el botón de exportar?",
        "wo ist das Gmail-Symbol?",
        "help me find the export button",
        "which icon is Gmail?",
        "box the settings button",
        "please box it",
        "check the box next to Remember me",
        "point at the export button",
        "outline the chart",
        "montre-moi le bouton Exporter",
        "muéstrame el botón de exportar",
        "zeig mir den Export-Knopf",
        "trouve le bouton Exporter",
        "encuentra el botón de exportar",
        "finde den Export-Knopf",
        "quelle icône est Gmail ?",
        "¿cuál es el icono de Gmail?",
        "welches Symbol ist Gmail?",
        "trouve le bouton Passer et clique dessus",
        "encuentra el botón y pulsa en él",
        "finde den Knopf und klicke ihn",
        "which button skips the ad? press it",
        "the export button, please",
        "draw a simple engine with circles",
        "highlight the total",
        "underline the heading",
        "annotate the diagram",
        "locate the close button",
    ]
    show_task_cases = [{"task": t, "want": show_task(t)} for t in show_tasks]

    elements = [
        {"role": "AXTextArea", "title": "Message #job-search"},
        {"role": "AXTextArea", "placeholder": "Reply to the filter thread"},
        {"role": "AXTextField", "placeholder": "Search messages"},
        {"role": "AXSearchField", "title": "Search"},
        {"role": "AXTextField", "title": "Search or start new chat"},
        {"role": "AXTextArea", "placeholder": "Add a comment..."},
        {"role": "AXTextArea", "placeholder": "Reply"},
        {"role": "AXTextArea", "placeholder": "Write a message..."},
        {"role": "AXTextArea", "placeholder": "Compose"},
        {"role": "AXTextArea", "title": "Post"},
        {"role": "AXTextField", "title": "Send a message"},
        {"role": "AXTextField", "title": "City"},
        {"role": "AXButton", "title": "Send"},
        {"role": "AXButton", "title": "Submit"},
        {"role": "AXSecureTextField"},
        {"role": "AXWebArea"},
        {"role": "document"},
        {"role": "custom_text_widget", "label": "Recherche"},
        {"role": "field", "label": "Buscar"},
        {"role": "combobox", "label": "Suche"},
        {"role": "password"},
        {"role": "AXTextArea", "title": "Type a message"},
        {"role": "AXTextArea", "title": "Send a reply"},
        {"role": "AXTextField", "title": "Lookup"},
        {"role": "AXStaticText", "title": "Filter"},
    ]
    field_cases = [
        {
            "el": el,
            "search": is_search_field(el),
            "message": is_message_field(el),
            "takes_text": _takes_text(el),
        }
        for el in elements
    ]

    norm_cases = [
        {"s": s, "want": norm_send(s)}
        for s in [
            "Hello  Sam",
            "  hello\tsam\n",
            "Straße",
            "  click   100 100 ",
            "",
            "   ",
            "CAFÉ\u00a0LATTE",
        ]
    ]

    draw_only_cases = []
    for task in [
        "Hey, can you skip the ad, please?",
        "show me the settings button",
        "what does the gear icon open?",
        "the export button, please",
        "how do I skip the ad",
        "mark all as read",
        "can you skip the ad?",
    ]:
        for guide, dry_run, drew, ran_action, draw_refused, answered, spoke in [
            (False, False, True, False, False, False, False),
            (False, False, True, False, False, False, True),
            (False, False, True, False, True, True, False),
            (False, False, True, False, True, False, True),
            (False, False, True, True, False, False, False),
            (True, False, True, False, False, False, False),
            (False, True, True, False, False, False, False),
            (False, False, False, False, False, False, False),
        ]:
            b = object.__new__(Brain)
            b.cfg = SimpleNamespace(guide=guide, dry_run=dry_run)
            b._drew = drew
            b._ran_action = ran_action
            b._draw_refused = draw_refused
            b._answered = answered
            b._spoke = spoke
            b.task = task
            draw_only_cases.append(
                {
                    "guide": guide,
                    "dry_run": dry_run,
                    "drew": drew,
                    "ran_action": ran_action,
                    "draw_refused": draw_refused,
                    "answered": answered,
                    "spoke": spoke,
                    "task": task,
                    "want": b._draw_only_done(),
                }
            )

    def ctx_dict(
        platform="macos",
        notes_app=None,
        front_app=None,
        opened=None,
        task="",
        held=(),
        focused_now=(),
    ):
        return {
            "platform": platform,
            "notes_app": notes_app,
            "front_app": front_app,
            "opened": opened,
            "task": task,
            "held": list(held),
            "focused_now": list(focused_now),
        }

    mail_body = {"role": "AXTextArea", "title": "Message body"}
    gmail_body = {"role": "AXTextArea", "label": "Message Body"}
    search_box = {"role": "AXTextField", "label": "Search"}
    unnamed_area = {"role": "AXTextArea"}
    send_btn = {"role": "AXButton", "title": "Send", "x": 90, "y": 90, "w": 20, "h": 20}
    row_sam = {"role": "AXRow", "title": "Sam", "x": 0, "y": 0, "w": 400, "h": 200}
    unnamed_btn = {"role": "AXButton", "x": 90, "y": 90, "w": 20, "h": 20}
    composer = {"role": "AXTextArea", "title": "Message #job-search"}
    msg_box = {"role": "AXTextArea", "label": "Type a message"}
    tbl_send = {
        "table": "t1",
        "frame_seq": 1,
        "frame": [1280, 831],
        "elements": [{"n": 1, **send_btn}],
    }
    tbl_search = {
        "table": "t2",
        "frame_seq": 1,
        "frame": [1280, 831],
        "elements": [
            {
                "n": 1,
                "role": "AXTextField",
                "title": "Search or start new chat",
                "x": 0,
                "y": 0,
                "w": 300,
                "h": 40,
            }
        ],
    }

    single_steps = [
        # Mail fields & shortcuts
        (
            ctx_dict(front_app="Mail", task="email Sam that it works"),
            {"typed": "Hi"},
            'type "Sam,\\nIt works."',
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [gmail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", task="email Sam"),
            {"typed": "Hi"},
            "press return",
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", task="email Sam"),
            {"typed": "Hi"},
            "press shift+return",
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", task="email Sam"),
            {"typed": "Hi"},
            "press cmd+return",
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", task="email Sam"),
            {},
            "press cmd+shift+d",
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", held=["cmd", "shift"], task="email Sam"),
            {},
            "press d",
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="email Sam"),
            {},
            "press cmd+shift+d",
            [unnamed_area],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="windows", front_app="OUTLOOK.EXE", task="email Sam"),
            {},
            "press alt+s",
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Slack", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [{"role": "AXTextArea", "title": "Chat", "id": "chat-body"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [{"role": "AXTextField", "title": "Subject"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Spark", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [{"role": "AXTextArea", "title": "Comment"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Thunderbird", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [unnamed_area],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", task="email Sam"),
            {"typed": "Hi"},
            'type "sam@example.com\\n"',
            [{"role": "AXTextField", "title": "To:"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", task="email Sam"),
            {"typed": "Hi"},
            'type "Hello\\n"',
            [{"role": "AXTextField", "title": "Subject"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", task="email Sam"),
            {"typed": "Hi"},
            'type "Body\\n"',
            [{"role": "AXWebArea"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Microsoft Outlook", task="email Sam"),
            {"typed": "Hi"},
            'type "Body\\n"',
            [unnamed_area],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="email Sam"),
            {"typed": "Hi"},
            'type "a@b.com\\n"',
            [{"role": "AXTextField", "title": "To recipients"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="email Sam"),
            {"typed": "Hi"},
            'type "a\\n"',
            [{"role": "AXTextField", "title": "cc"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="email Sam"),
            {"typed": "Hi"},
            'type "a\\n"',
            [{"role": "AXTextField", "placeholder": "Bcc"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="email Sam"),
            {"typed": "Hi"},
            'type "a\\n"',
            [{"role": "AXTextArea", "label": "E-mail body"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app=None, opened="Slack", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [{"role": "AXTextField", "title": "To"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(notes_app="Slack", front_app="Mail", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Superhuman", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [unnamed_area],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mailspring", task="email Sam"),
            {"typed": "Hi"},
            'type "Hi\\n"',
            [unnamed_area],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="ProtonMail", task="email Sam"),
            {},
            "press cmd+shift+d",
            [mail_body],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Mail", held=["control"], task="email Sam"),
            {"typed": "Hi"},
            "press return",
            [mail_body],
            [],
            None,
            None,
        ),
        # Clicks, el_press, hidden send, unnamed button
        (
            ctx_dict(notes_app="WhatsApp", task="tell Sam it works"),
            {"typed_since_click": "a"},
            "click 100 100",
            [],
            [send_btn],
            None,
            None,
        ),
        (
            ctx_dict(notes_app="WhatsApp", task="tell Sam it works"),
            {"typed_since_click": "a"},
            "click 100 100",
            [],
            [row_sam, send_btn],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="let Sam know it works"),
            {"typed_since_click": "a"},
            "click 100 100",
            [],
            [send_btn],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="answer Sara on LinkedIn"),
            {"typed_since_click": "a"},
            "click 100 100",
            [],
            [unnamed_btn],
            None,
            None,
        ),
        (
            ctx_dict(notes_app="WhatsApp", task="tell Sam it works"),
            {"typed_since_click": "a"},
            "click 1240 780",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(notes_app="WhatsApp", task="tell Sam it works"),
            {"typed_since_click": "   "},
            "click 1240 780",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="open the file"),
            {"typed_since_click": "a"},
            "click 1240 780",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Notes", task="save note"),
            {},
            "press #1",
            [],
            [],
            tbl_send,
            None,
        ),
        (
            ctx_dict(front_app="Notes", task="save note"),
            {"typed_since_click": "x"},
            "double 100 100",
            [],
            [send_btn],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Notes", task="save note"),
            {"typed_since_click": "x"},
            "click 100 100",
            [],
            [row_sam],
            None,
            None,
        ),
        # Focused send buttons
        (
            ctx_dict(front_app="Google Chrome", task="finish the feedback form"),
            {},
            "press space",
            [{"role": "AXButton", "title": "Send"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="finish the feedback form"),
            {},
            "press return",
            [{"role": "AXButton", "title": "Submit"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="finish the feedback form"),
            {},
            "hold space",
            [{"role": "AXButton", "title": "Post"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="finish the feedback form"),
            {},
            'type " "',
            [{"role": "AXButton", "title": "Reply"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="finish the feedback form"),
            {},
            "press shift+space",
            [{"role": "AXButton", "title": "Send"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="finish the feedback form"),
            {},
            "press cmd+space",
            [{"role": "AXButton", "title": "Send"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="finish the feedback form"),
            {},
            'type "hi there"',
            [{"role": "AXTextField", "placeholder": "Send a message"}],
            [],
            None,
            None,
        ),
        # Return in search, message, chat vs non-chat
        (
            ctx_dict(task="send Sam a message"),
            {"typed": "a"},
            "press return",
            [search_box],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Slack", task="say hi in job-search"),
            {"typed": "hi"},
            "press return",
            [composer],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Numbers", task="put 42 in B2"),
            {"typed": "42"},
            "press return",
            [{"role": "AXTextField", "title": "B2"}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Terminal", task="run ls and then pwd"),
            {"typed": "ls"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="open the report file"),
            {"typed": ""},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="add great work under the video"),
            {"typed": "great"},
            "press return",
            [{"role": "AXTextArea", "placeholder": "Add a comment..."}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="add great work under the video"),
            {"typed": ""},
            "press return",
            [{"role": "AXTextArea", "placeholder": "Add a comment..."}],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="commit message edit"),
            {"typed": "fix"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="error message check"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="text field test"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="tell me the time"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="ask me later"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="write to Sam"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="let Sam know"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="text Sam"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="envoyer à Sam"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="enviar a Sam"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="antworte Sam"),
            {"typed": "ok"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(task="reply to Sam"),
            {"typed": "hi"},
            "hold return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(task="reply to Sam"),
            {"typed": "hi"},
            "press enter",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="send"),
            {"typed": "a"},
            'type "b\\rc"',
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(front_app="Google Chrome", task="add comment"),
            {"typed": ""},
            'type #1 "hi\\n"',
            [],
            [],
            tbl_search,
            None,
        ),
        # Openers: seen via search box or launcher frontmost app, blocked on message box or chat app or non-GNOME/KDE linux
        (
            ctx_dict(
                platform="macos",
                front_app="Google Chrome",
                task="message Sam",
                focused_now=[search_box],
            ),
            {"in_opener": "app", "typed": "wa"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="macos", front_app="Spotlight", task="message Sam"),
            {"in_opener": "app", "typed": "wa"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(
                platform="windows", front_app="SearchHost.exe", task="message Sam"
            ),
            {"in_opener": "app", "typed": "wa"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="linux", front_app="gnome-shell", task="message Sam"),
            {"in_opener": "app", "typed": "wa"},
            "press return",
            [],
            [],
            None,
            "ubuntu:GNOME",
        ),
        (
            ctx_dict(platform="macos", front_app="Google Chrome", task="message Sam"),
            {"in_opener": "address", "typed": "wa"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(
                platform="macos",
                front_app="Google Chrome",
                task="message Sam",
                focused_now=[search_box],
            ),
            {"in_opener": "address", "typed": "wa"},
            "press return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(
                platform="macos",
                front_app="Google Chrome",
                task="message Sam",
                focused_now=[search_box],
            ),
            {"in_opener": "app", "typed": "wa"},
            "press return",
            [msg_box],
            [],
            None,
            None,
        ),
        (
            ctx_dict(
                platform="macos",
                front_app="Google Chrome",
                task="message Sam",
                focused_now=[search_box],
            ),
            {"in_opener": "app", "typed": "wa"},
            "press cmd+return",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="macos", front_app="Google Chrome", task="message Sam"),
            {"in_opener": "app", "typed": "wa"},
            "press return",
            [unnamed_area],
            [],
            None,
            None,
        ),
        (
            ctx_dict(
                platform="macos",
                front_app="Google Chrome",
                task="message Sam",
                focused_now=[search_box],
            ),
            {"in_opener": "app", "typed": "wa"},
            'type "x"',
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="macos", front_app="Google Chrome", task="message Sam"),
            {},
            "press cmd+space",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="macos", front_app="Google Chrome", task="message Sam"),
            {"in_opener": "app"},
            "press cmd+space",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="macos", front_app="Google Chrome", task="message Sam"),
            {},
            "press cmd+l",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="macos", front_app="Slack", task="message Sam"),
            {},
            "press cmd+l",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="macos", front_app=None, task="message Sam"),
            {},
            "press cmd+l",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="linux", front_app=None, task="message Sam"),
            {},
            "press win",
            [],
            [],
            None,
            "GNOME",
        ),
        (
            ctx_dict(platform="linux", front_app=None, task="message Sam"),
            {},
            "press win",
            [],
            [],
            None,
            "i3",
        ),
        (
            ctx_dict(platform="linux", front_app=None, task="message Sam"),
            {},
            "press alt+f2",
            [],
            [],
            None,
            "KDE",
        ),
        (
            ctx_dict(platform="windows", front_app=None, task="message Sam"),
            {},
            "press win",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="windows", front_app="Google Chrome", task="message Sam"),
            {"in_opener": "address"},
            "press ctrl+a",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="windows", front_app="Google Chrome", task="message Sam"),
            {"in_opener": "address"},
            "press down",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="windows", front_app="Google Chrome", task="message Sam"),
            {"in_opener": "address"},
            "press tab",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="windows", front_app="Google Chrome", task="message Sam"),
            {"in_opener": "address"},
            'type "x\\t"',
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="windows", front_app="Google Chrome", task="message Sam"),
            {"in_opener": "address"},
            "move 10 10",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(platform="windows", front_app="Google Chrome", task="message Sam"),
            {"in_opener": "address"},
            "wait 100",
            [],
            [],
            None,
            None,
        ),
        (
            ctx_dict(
                platform="windows",
                front_app="Google Chrome",
                task="message Sam",
                held=["shift"],
            ),
            {"in_opener": "address"},
            "press down",
            [],
            [],
            None,
            None,
        ),
    ]

    single_cases = []
    for ctx, state, line, focused, hits, table, desktop in single_steps:
        b = make_stub_brain(ctx, state=state, hits=hits, xdg_desktop=desktop)
        cmd = parse_cmd(line, table=table)
        sends = b._sends(cmd, focused)
        key = list(b._send_key(cmd, focused)) if sends else None
        reason = None
        if key is not None:
            v = SimpleNamespace(
                action="allow",
                reason="",
                force=False,
                risk=0.0,
                decision_ms=0.0,
                backend="fake",
            )
            rv = b._resend_verdict(cmd, v, tuple(key))
            reason = rv.reason if rv.reason else None
        b._note_typed(cmd, focused, sends)
        single_cases.append(
            {
                "ctx": ctx,
                "state": state,
                "line": line,
                "table": table,
                "focused": focused,
                "hits": hits,
                "desktop": desktop,
                "key": key,
                "reason": reason,
                "after": {
                    "typed": b._typed,
                    "typed_since_click": b._typed_since_click,
                    "in_opener": b._in_opener,
                },
            }
        )

    # Multi-turn traces covering carry, same-message resend, earlier-turn resend, opener sequences, and typed-buffer capping.
    traces = [
        {
            "name": "same_send_other_case_and_spacing",
            "ctx": ctx_dict(front_app="WhatsApp", task="send hello to Sam"),
            "desktop": None,
            "steps": [
                {"turn": 1, "line": 'type "Hello  Sam"', "focused": [], "hits": []},
                {"turn": 1, "line": "press return", "focused": [], "hits": []},
                {"turn": 1, "line": 'type "hello sam"', "focused": [], "hits": []},
                {"turn": 1, "line": "press return", "focused": [], "hits": []},
            ],
        },
        {
            "name": "contact_search_then_message",
            "ctx": ctx_dict(front_app="WhatsApp", task="send hello to Sam on WhatsApp"),
            "desktop": None,
            "steps": [
                {"turn": 1, "line": 'type "Sam"', "focused": [], "hits": []},
                {"turn": 1, "line": "press return", "focused": [], "hits": []},
                {"turn": 1, "line": 'type "hello"', "focused": [], "hits": []},
                {"turn": 1, "line": "press return", "focused": [], "hits": []},
                {"turn": 2, "line": 'type "again"', "focused": [], "hits": []},
                {"turn": 2, "line": "press return", "focused": [], "hits": []},
            ],
        },
        {
            "name": "return_enter_newline_cmd_return_are_one_send",
            "ctx": ctx_dict(front_app="WhatsApp", task="send hello to Sam"),
            "desktop": None,
            "steps": [
                {"turn": 1, "line": 'type "hello"', "focused": [], "hits": []},
                {"turn": 1, "line": "press return", "focused": [], "hits": []},
                {"turn": 1, "line": 'type "hello\\n"', "focused": [], "hits": []},
                {"turn": 1, "line": 'type "hello"', "focused": [], "hits": []},
                {"turn": 1, "line": "press enter", "focused": [], "hits": []},
                {"turn": 1, "line": 'type "hello"', "focused": [], "hits": []},
                {"turn": 1, "line": "press cmd+return", "focused": [], "hits": []},
            ],
        },
        {
            "name": "opener_then_first_and_second_message_macos",
            "ctx": ctx_dict(
                platform="macos",
                front_app="Google Chrome",
                task="message Sam on WhatsApp",
                focused_now=[search_box],
            ),
            "desktop": None,
            "steps": [
                {"turn": 1, "line": "press cmd+space", "focused": [], "hits": []},
                {
                    "turn": 1,
                    "line": 'type "whatsapp"',
                    "focused": [search_box],
                    "hits": [],
                },
                {
                    "turn": 1,
                    "line": "press return",
                    "focused": [search_box],
                    "hits": [],
                },
                {"turn": 2, "line": "click 640 700", "focused": [], "hits": []},
                {
                    "turn": 2,
                    "line": 'type "Running late"',
                    "focused": [unnamed_area],
                    "hits": [],
                },
                {
                    "turn": 2,
                    "line": "press return",
                    "focused": [unnamed_area],
                    "hits": [],
                },
                {
                    "turn": 3,
                    "line": 'type "Running late!"',
                    "focused": [unnamed_area],
                    "hits": [],
                },
                {
                    "turn": 3,
                    "line": "press return",
                    "focused": [unnamed_area],
                    "hits": [],
                },
            ],
        },
        {
            "name": "opener_clicked_out_windows",
            "ctx": ctx_dict(
                platform="windows",
                front_app="Google Chrome",
                task="message Sam on WhatsApp",
                focused_now=[search_box],
            ),
            "desktop": None,
            "steps": [
                {"turn": 1, "line": "press win", "focused": [], "hits": []},
                {"turn": 1, "line": "click 640 700", "focused": [], "hits": []},
                {
                    "turn": 1,
                    "line": 'type "Running late"',
                    "focused": [unnamed_area],
                    "hits": [],
                },
                {
                    "turn": 1,
                    "line": "press return",
                    "focused": [unnamed_area],
                    "hits": [],
                },
                {
                    "turn": 2,
                    "line": 'type "Running later"',
                    "focused": [unnamed_area],
                    "hits": [],
                },
                {
                    "turn": 2,
                    "line": "press return",
                    "focused": [unnamed_area],
                    "hits": [],
                },
            ],
        },
        {
            "name": "long_typed_tail_500_chars_unicode",
            "ctx": ctx_dict(front_app="WhatsApp", task="send message"),
            "desktop": None,
            "steps": [
                {
                    "turn": 1,
                    "line": 'type "' + ("é" * 400) + '"',
                    "focused": [],
                    "hits": [],
                },
                {
                    "turn": 1,
                    "line": 'type "' + ("a" * 200) + '"',
                    "focused": [],
                    "hits": [],
                },
                {"turn": 1, "line": "press return", "focused": [], "hits": []},
            ],
        },
    ]

    trace_cases = []
    for tr in traces:
        b = make_stub_brain(tr["ctx"], xdg_desktop=tr["desktop"])
        out_steps = []
        for step in tr["steps"]:
            b._turn_no = step["turn"]
            b._gate_hits = lambda x, y, h=step["hits"]: list(h)
            cmd = parse_cmd(step["line"])
            sends = b._sends(cmd, step["focused"])
            key = list(b._send_key(cmd, step["focused"])) if sends else None
            reason = None
            if key is not None:
                v = SimpleNamespace(
                    action="allow",
                    reason="",
                    force=False,
                    risk=0.0,
                    decision_ms=0.0,
                    backend="fake",
                )
                rv = b._resend_verdict(cmd, v, tuple(key))
                reason = rv.reason if rv.reason else None
                b._sent.append((step["turn"], tuple(key)))
            b._note_typed(cmd, step["focused"], sends)
            out_steps.append(
                {
                    **step,
                    "key": key,
                    "reason": reason,
                    "after": {
                        "typed": b._typed,
                        "typed_since_click": b._typed_since_click,
                        "in_opener": b._in_opener,
                    },
                }
            )
        trace_cases.append(
            {
                "name": tr["name"],
                "ctx": tr["ctx"],
                "desktop": tr["desktop"],
                "steps": out_steps,
            }
        )

    # carry_sends case
    b1 = make_stub_brain(ctx_dict(front_app="WhatsApp", task="send hi to Sam"))
    c1 = parse_cmd('type "hi"')
    b1._note_typed(c1, [], b1._sends(c1, []))
    c2 = parse_cmd("press return")
    k1 = b1._send_key(c2, [])
    b1._sent.append((1, k1))
    b2 = make_stub_brain(ctx_dict(front_app="WhatsApp", task="send hi to Sam"))
    b2.carry_sends(b1)
    c3 = parse_cmd('type "hi there"')
    b2._note_typed(c3, [], b2._sends(c3, []))
    c4 = parse_cmd("press return")
    k2 = b2._send_key(c4, [])
    v = SimpleNamespace(
        action="allow",
        reason="",
        force=False,
        risk=0.0,
        decision_ms=0.0,
        backend="fake",
    )
    carry_case = {
        "first_key": list(k1),
        "second_key": list(k2),
        "reason": b2._resend_verdict(c4, v, k2).reason,
        "carried_turn": b2._sent[0][0],
    }

    return {
        "show_task": show_task_cases,
        "fields": field_cases,
        "norm_send": norm_cases,
        "draw_only_done": draw_only_cases,
        "single": single_cases,
        "traces": trace_cases,
        "carry": carry_case,
    }


def _load_bench():
    path = Path(
        "/private/tmp/claude-501/s/266241787212/scratchpad/ff-up/scripts/bench_wait.py"
    )
    spec = importlib.util.spec_from_file_location("bench_wait", path)
    mod = importlib.util.module_from_spec(spec)
    sys.modules["bench_wait"] = mod
    spec.loader.exec_module(mod)
    return mod


def _sframe(d):
    meta = {}
    if d.get("captured") is not None:
        meta["captured"] = d["captured"]
    if d.get("client_ts") is not None:
        meta["client_ts"] = d["client_ts"]
    if d.get("changed_rect") is not None:
        meta["changed_rect"] = d["changed_rect"]
    if d.get("windows") is not None:
        meta["windows"] = d["windows"]
    f = Frame(
        b"",
        d.get("width", 1280),
        d.get("height", 800),
        d["t"],
        changed=d.get("changed", True),
        meta=meta,
    )
    f.seq = d.get("seq", 0)
    return f


def _fdict(f):
    return {
        "seq": f.seq,
        "t": f.t,
        "captured": f.meta.get("captured"),
        "client_ts": f.meta.get("client_ts"),
        "width": f.width,
        "height": f.height,
        "changed": f.changed,
        "changed_rect": f.meta.get("changed_rect"),
        "windows": f.meta.get("windows"),
    }


def record_settle():
    bench = _load_bench()
    W, H = 1280, 800

    # shows_after
    sa_inputs = [
        ({"seq": 1, "t": 9.9, "captured": 1.6, "client_ts": None}, 10.0, 1.5),
        ({"seq": 2, "t": 10.5, "captured": 1.4, "client_ts": None}, 10.0, 1.5),
        ({"seq": 3, "t": 10.5, "captured": 1.5, "client_ts": None}, 10.0, 1.5),
        ({"seq": 4, "t": 10.5, "captured": None, "client_ts": None}, 10.0, 1.5),
        ({"seq": 5, "t": 9.9, "captured": None, "client_ts": None}, 10.0, 1.5),
        ({"seq": 6, "t": 9.9, "captured": 1.6, "client_ts": None}, 10.0, None),
        ({"seq": 7, "t": 10.5, "captured": None, "client_ts": 1.4}, 10.0, 1.5),
        ({"seq": 8, "t": 10.5, "captured": None, "client_ts": 1.5}, 10.0, 1.5),
        ({"seq": 9, "t": 10.5, "captured": None, "client_ts": 1.6}, 10.0, 1.5),
        ({"seq": 10, "t": 9.9, "captured": None, "client_ts": 1.6}, 10.0, 1.5),
        ({"seq": 11, "t": 10.5, "captured": 1.6, "client_ts": 1.4}, 10.0, 1.5),
    ]
    shows_after_cases = [
        {
            "frame": {
                **fd,
                "width": W,
                "height": H,
                "changed": True,
                "changed_rect": None,
                "windows": None,
            },
            "t": t,
            "client_t": ct,
            "want": shows_after(_sframe(fd), t, ct),
        }
        for fd, t, ct in sa_inputs
    ]

    # churn + real_changes + changing_until
    def mk(seq, t, rect=None, windows=1, changed=True, captured=None, client_ts=None):
        return {
            "seq": seq,
            "t": t,
            "captured": captured,
            "client_ts": client_ts,
            "width": W,
            "height": H,
            "changed": changed,
            "changed_rect": rect,
            "windows": windows,
        }

    video = [100, 100, 640, 360]
    rc_specs = [
        (
            0.0,
            0.5,
            None,
            [
                mk(1, -1.0, video),
                mk(2, -0.5, video),
                mk(3, 0.2, video),
                mk(4, 0.4, [310, 306, 2, 18]),
            ],
        ),
        (
            0.0,
            0.5,
            None,
            [
                mk(1, -1.0, video),
                mk(2, -0.5, video),
                mk(3, 0.2, video),
                mk(4, 0.45, [900, 500, 200, 60]),
            ],
        ),
        (
            0.0,
            0.3,
            None,
            [mk(1, -0.5, [100, 100, 300, 300]), mk(2, 0.2, [120, 120, 100, 100])],
        ),
        (0.0, 0.3, None, [mk(1, -0.25, [], changed=False), mk(2, 0.25, [])]),
        (0.0, 0.3, None, [mk(1, 0.25, [], changed=False)]),
        (0.0, 0.3, None, [mk(1, 0.25, None)]),
        (0.0, 0.6, None, [mk(1, 0.25, [0, 0, 200, 200])]),
        (
            0.0,
            0.3,
            None,
            [
                mk(1, -1.0, [0, 0, 1000, 700]),
                mk(2, -0.5, [0, 0, 1000, 700]),
                mk(3, 0.2, [0, 0, 100, 100]),
            ],
        ),
        (
            10.0,
            10.2,
            1.5,
            [
                mk(1, 9.9, [0, 0, 200, 200], captured=1.6),
                mk(2, 10.5, [0, 0, 200, 200], captured=1.4),
            ],
        ),
    ]
    real_change_cases = []
    for since, now, ct, fs in rc_specs:
        frames = [_sframe(f) for f in fs]
        v = View(since, now, frames, client_t=ct)
        real_change_cases.append(
            {
                "since": since,
                "now": now,
                "client_t": ct,
                "frames": fs,
                "churn": churn_areas(frames, since, ct),
                "real_seqs": [f.seq for f in real_changes(v)],
                "changing_until": changing_until(v, settle.QUIET_S),
            }
        )

    # local_look
    spin = [620, 380, 40, 40]
    busy_tbl = {
        "table": "b1",
        "frame_seq": 3,
        "frame": [W, H],
        "elements": [
            {
                "n": 1,
                "role": "AXProgressIndicator",
                "x": 300,
                "y": 396,
                "w": 600,
                "h": 10,
            }
        ],
    }
    stale_tbl = {
        "table": "b2",
        "frame_seq": 1,
        "frame": [W, H],
        "elements": [
            {
                "n": 1,
                "role": "AXProgressIndicator",
                "x": 300,
                "y": 396,
                "w": 600,
                "h": 10,
            }
        ],
    }
    still_tbl = {
        "table": "b3",
        "frame_seq": 2,
        "frame": [W, H],
        "elements": [
            {
                "n": 1,
                "role": "AXProgressIndicator",
                "x": 40,
                "y": 700,
                "w": 300,
                "h": 10,
            }
        ],
    }
    local_specs = [
        (0.0, 1.0, False, None, [mk(1, -0.25), mk(2, 0.25, [400, 300, 120, 40])]),
        (
            0.0,
            0.8,
            False,
            None,
            [mk(1, -0.25), mk(2, 0.25, spin), mk(3, 0.5, spin), mk(4, 0.75, spin)],
        ),
        (
            0.0,
            0.4,
            False,
            None,
            [
                mk(1, -0.2, [600, 20, 32, 32]),
                mk(2, 0.1, [600, 20, 32, 32]),
                mk(3, 0.25, [600, 20, 32, 32]),
            ],
        ),
        (
            0.0,
            1.0,
            False,
            busy_tbl,
            [
                mk(1, -0.25),
                mk(2, 0.5, [300, 400, 90, 3]),
                mk(3, 0.75, [300, 400, 120, 3]),
            ],
        ),
        (
            0.0,
            1.0,
            False,
            stale_tbl,
            [
                mk(1, -0.25),
                mk(2, 0.5, [300, 400, 90, 3]),
                mk(3, 0.75, [300, 400, 120, 3]),
            ],
        ),
        (0.0, 1.0, False, still_tbl, [mk(1, -0.25), mk(2, 0.25, [400, 300, 120, 40])]),
        (
            0.0,
            0.4,
            False,
            None,
            [mk(1, -0.25, windows=1), mk(2, 0.25, [340, 0, 600, 400], windows=2)],
        ),
        (
            0.0,
            1.0,
            False,
            None,
            [mk(1, -0.25, windows=1), mk(2, 0.25, [340, 0, 600, 400], windows=2)],
        ),
        (0.0, 1.0, True, None, []),
    ]
    local_look_cases = []
    for since, now, other, tbl_data, fs in local_specs:
        frames = [_sframe(f) for f in fs]
        tbl = parse_table(tbl_data) if tbl_data else None
        sig = asyncio.run(
            LocalJudge().look(View(since, now, frames, table=tbl, other_acting=other))
        )
        local_look_cases.append(
            {
                "since": since,
                "now": now,
                "other_acting": other,
                "table": tbl_data,
                "frames": fs,
                "want": {
                    "loading": sig.loading,
                    "opening": sig.opening,
                    "other_acting": sig.other_acting,
                },
            }
        )

    # StepPlan.decide sequences
    plan_cases = []
    plan_seq = [
        (
            1.0,
            [mk(1, 0.9, [0, 0, 100, 100])],
            {"loading": 0.7, "opening": None, "other_acting": None},
            0.3,
        ),
        (
            1.0,
            [mk(1, 0.9, [0, 0, 100, 100])],
            {"loading": None, "opening": 0.95, "other_acting": None},
            0.3,
        ),
        (
            1.0,
            [mk(1, 0.5, [0, 0, 100, 100])],
            {"loading": None, "opening": 0.95, "other_acting": None},
            0.3,
        ),
        (
            1.0,
            [mk(1, 0.5, [0, 0, 100, 100])],
            {"loading": None, "opening": None, "other_acting": 1.0},
            0.3,
        ),
        (1.0, [], {"loading": 0.5, "opening": None, "other_acting": None}, 0.3),
        (1.3, [], {"loading": 0.5, "opening": None, "other_acting": None}, 0.3),
        (1.0, [], {"loading": 0.1, "opening": 0.2, "other_acting": 0.0}, 0.3),
        (1.0, [], {"loading": None, "opening": None, "other_acting": None}, 0.3),
    ]
    plan = StepPlan()
    for i, (now, fs, sig_d, recheck) in enumerate(plan_seq):
        if i not in (5,):  # keep rechecked state across 4->5 only
            plan = StepPlan()
        v = View(0.0, now, [_sframe(f) for f in fs])
        d = plan.decide(v, Signals(**sig_d), recheck)
        plan_cases.append(
            {
                "fresh": i != 5,
                "now": now,
                "frames": fs,
                "signals": sig_d,
                "recheck_s": recheck,
                "want": {"act": d.act, "reason": d.reason, "wake_at": d.wake_at},
            }
        )

    # may_end_early
    may_end_cases = [
        {"after": None, "want": may_end_early(None)},
        {"after": [], "want": may_end_early([])},
        {
            "after": ["el_press", "done"],
            "want": may_end_early(
                [SimpleNamespace(verb="el_press"), SimpleNamespace(verb="done")]
            ),
        },
        {
            "after": ["el_type", "say", "wait"],
            "want": may_end_early(
                [
                    SimpleNamespace(verb="el_type"),
                    SimpleNamespace(verb="say"),
                    SimpleNamespace(verb="wait"),
                ]
            ),
        },
        {
            "after": ["el_press", "click"],
            "want": may_end_early(
                [SimpleNamespace(verb="el_press"), SimpleNamespace(verb="click")]
            ),
        },
        {
            "after": ["el_press", "press"],
            "want": may_end_early(
                [SimpleNamespace(verb="el_press"), SimpleNamespace(verb="press")]
            ),
        },
        {
            "after": ["el_press", "type"],
            "want": may_end_early(
                [SimpleNamespace(verb="el_press"), SimpleNamespace(verb="type")]
            ),
        },
        {
            "after": ["answer", "el_answer", "note", "task", "el_focus"],
            "want": may_end_early(
                [
                    SimpleNamespace(verb=v)
                    for v in ("answer", "el_answer", "note", "task", "el_focus")
                ]
            ),
        },
    ]

    # wait_reason
    wr_cases = []
    for answers, thresh in [
        ([("page_loading", 0.1), ("sheet_opening", 0.1), ("agent_acting", 0.1)], 0.7),
        ([("page_loading", 0.69), ("sheet_opening", 0.1), ("agent_acting", 0.1)], 0.7),
        ([("page_loading", 0.7), ("sheet_opening", 0.9), ("agent_acting", 0.8)], 0.7),
        ([("page_loading", 0.1), ("sheet_opening", 0.9), ("agent_acting", 0.8)], 0.7),
        ([("page_loading", 0.1), ("sheet_opening", 0.1), ("agent_acting", 0.8)], 0.7),
        (
            [("page_loading", None), ("sheet_opening", None), ("agent_acting", None)],
            0.7,
        ),
        ([], 0.7),
        ([("other", 0.99), ("page_loading", 0.5)], 0.5),
    ]:
        ans_objs = [Answer(n, "predicate", probability=p) for n, p in answers]
        wr_cases.append(
            {
                "answers": answers,
                "threshold": thresh,
                "want": wait_reason(ans_objs, thresh),
            }
        )

    # Full ActOrWait virtual-clock replays (bench_wait scenarios + edge cases)
    class FixedJudge:
        name = "fixed"
        recheck_s = 0.3

        def __init__(self, sig):
            self.sig = sig

        async def look(self, view):
            return Signals(**self.sig)

    def run_replay(
        name,
        frames_in,
        rule_kind,
        rule_arg,
        judge_kind,
        judge_sig=None,
        table_spec=None,
        acting_until=None,
        stop_at=None,
        quiet_s=None,
    ):
        clock = bench.VirtualClock()
        frames = [_sframe(f) for f in frames_in]
        ring = bench.VirtualRing(frames, clock)
        # Re-stamp seq in timeline order to match VirtualRing
        fs_sorted = [_fdict(f) for f in ring.timeline]

        def table_fn(f):
            if table_spec and table_spec["from"] <= clock.t <= table_spec["until"]:
                x, y, w, h = table_spec["rect"]
                return type(
                    "Table",
                    (),
                    {
                        "elements": {
                            1: {
                                "role": table_spec["role"],
                                "x": x,
                                "y": y,
                                "w": w,
                                "h": h,
                            }
                        }
                    },
                )()
            return None

        def acting():
            return acting_until is not None and clock.t < acting_until

        def stopped():
            return stop_at is not None and clock.t >= stop_at

        judge = LocalJudge() if judge_kind == "local" else FixedJudge(judge_sig or {})
        kw = {}
        if quiet_s is not None:
            kw["quiet_s"] = quiet_s
        if rule_kind == "settle":
            rule = settle_rule(rule_arg)
        elif rule_kind == "early":
            rule = early_wait_rule()
        elif rule_kind == "wait_line":
            rule = wait_line_rule(rule_arg)
        else:
            rule = rule_kind

        out = asyncio.run(
            ActOrWait(
                ring,
                judge,
                clock,
                stopped=stopped,
                table=table_fn,
                other_acting=acting,
                **kw,
            ).wait(0.0, **rule)
        )
        return {
            "name": name,
            "frames": fs_sorted,
            "rule_kind": rule_kind,
            "rule_arg": rule_arg,
            "judge_kind": judge_kind,
            "judge_sig": judge_sig,
            "table_spec": table_spec,
            "acting_until": acting_until,
            "stop_at": stop_at,
            "quiet_s": quiet_s,
            "want": {
                "end_t": clock.t,
                "waited_s": out.waited_s,
                "reason": out.reason,
                "changed_seq": out.changed.seq if out.changed else None,
                "looks": out.looks,
                "asks": out.asks,
                "waits": out.waits,
            },
        }

    replays = []
    for sc in bench.scenarios():
        fs = [_fdict(f) for f in sc.frames]
        if sc.wait_ms is not None:
            replays.append(
                run_replay(
                    sc.name,
                    fs,
                    "wait_line",
                    sc.wait_ms / 1000,
                    "local",
                    table_spec=sc.table,
                    acting_until=sc.acting_until,
                )
            )
        else:
            replays.append(
                run_replay(
                    sc.name,
                    fs,
                    "settle",
                    bench.REACT_S,
                    "local",
                    table_spec=sc.table,
                    acting_until=sc.acting_until,
                )
            )

    # Extra ActOrWait edge cases from test_act_or_wait.py
    replays.append(
        run_replay(
            "wrong_wait_hits_cap",
            [mk(1, -0.5), mk(2, 0.25, [0, 0, 300, 300])],
            {
                "react_s": 1.5,
                "cap_s": 4.0,
                "need_reaction": True,
                "trust_first": False,
                "min_changes": 1,
                "quiet_s": None,
            },
            None,
            "fixed",
            judge_sig={"loading": 0.99},
        )
    )
    replays.append(
        run_replay(
            "never_settles_hits_cap",
            [mk(1, -0.5)]
            + [mk(i + 1, 0.25 * i, [0, 0, 900, 700]) for i in range(1, 40)],
            {
                "react_s": 1.5,
                "cap_s": 2.0,
                "need_reaction": True,
                "trust_first": False,
                "min_changes": 1,
                "quiet_s": None,
            },
            None,
            "fixed",
            judge_sig={},
        )
    )
    replays.append(
        run_replay(
            "no_reaction_reported",
            [mk(1, -0.5)],
            {
                "react_s": 1.5,
                "cap_s": 4.0,
                "need_reaction": True,
                "trust_first": False,
                "min_changes": 1,
                "quiet_s": None,
            },
            None,
            "fixed",
            judge_sig={},
        )
    )
    replays.append(
        run_replay(
            "trust_first_vs_not",
            [mk(1, -0.5), mk(2, 0.25, [400, 300, 120, 40])],
            {
                "react_s": 1.5,
                "cap_s": 4.0,
                "need_reaction": True,
                "trust_first": True,
                "min_changes": 1,
                "quiet_s": None,
            },
            None,
            "local",
        )
    )
    replays.append(
        run_replay(
            "no_trust_first_waits_quiet",
            [mk(1, -0.5), mk(2, 0.25, [400, 300, 120, 40])],
            {
                "react_s": 1.5,
                "cap_s": 4.0,
                "need_reaction": False,
                "trust_first": False,
                "min_changes": 1,
                "quiet_s": None,
            },
            None,
            "local",
        )
    )
    replays.append(
        run_replay(
            "stopped_at_reaction",
            [mk(1, -0.5), mk(2, 0.5, [400, 300, 120, 40])],
            "settle",
            1.5,
            "local",
            stop_at=0.5,
        )
    )
    replays.append(
        run_replay(
            "early_wait_rule_with_loading",
            [mk(1, -0.5), mk(2, 0.25, [400, 300, 120, 40])],
            "early",
            None,
            "fixed",
            judge_sig={"loading": 0.9},
        )
    )
    replays.append(
        run_replay(
            "wait_line_only_one_change_hits_cap",
            [mk(1, -0.5), mk(2, 0.1, [0, 0, 600, 400])],
            "wait_line",
            0.5,
            "local",
        )
    )
    replays.append(
        run_replay(
            "wait_line_two_changes_settles_early",
            [mk(1, -0.5), mk(2, 0.1, [0, 0, 600, 400]), mk(3, 0.2, [0, 0, 600, 400])],
            "wait_line",
            3.0,
            "local",
        )
    )
    replays.append(
        run_replay(
            "unsure_rechecks_once_then_acts",
            [mk(1, -0.5), mk(2, 0.25, [400, 300, 120, 40])],
            {
                "react_s": 1.5,
                "cap_s": 4.0,
                "need_reaction": True,
                "trust_first": True,
                "min_changes": 1,
                "quiet_s": None,
            },
            None,
            "fixed",
            judge_sig={"loading": 0.5},
        )
    )

    return {
        "shows_after": shows_after_cases,
        "real_changes": real_change_cases,
        "local_look": local_look_cases,
        "plan": plan_cases,
        "may_end_early": may_end_cases,
        "wait_reason": wr_cases,
        "replays": replays,
    }


def record_table_proof():
    W, H = 1280, 800
    FIELD = {
        "n": 1,
        "role": "AXTextField",
        "placeholder": "Search",
        "x": 4,
        "y": 4,
        "w": 60,
        "h": 12,
    }
    SEARCH = {
        "n": 2,
        "role": "AXButton",
        "title": "Search",
        "id": "search-button",
        "x": 68,
        "y": 4,
        "w": 24,
        "h": 12,
    }
    RESULT = {
        "n": 3,
        "role": "AXStaticText",
        "value": "No results",
        "id": "result-label",
        "x": 4,
        "y": 24,
        "w": 80,
        "h": 12,
    }
    SEND = {
        "n": 4,
        "role": "AXButton",
        "title": "Send",
        "id": "send-button",
        "x": 4,
        "y": 48,
        "w": 30,
        "h": 12,
    }
    ACTIONS = {
        "n": 5,
        "role": "AXButton",
        "title": "Actions",
        "id": "actions-button",
        "x": 4,
        "y": 76,
        "w": 40,
        "h": 14,
    }
    ARCHIVE = {
        "n": 7,
        "role": "AXMenuItem",
        "title": "Archive",
        "id": "menu-archive",
        "x": 50,
        "y": 60,
        "w": 40,
        "h": 12,
        "layer": "menu",
    }
    OPENED = {
        "n": 8,
        "role": "AXStaticText",
        "value": "Nothing opened",
        "id": "opened-label",
        "x": 50,
        "y": 80,
        "w": 60,
        "h": 12,
    }

    def pld(*els, seq=1, table=None, size=(W, H), truncated=False):
        d = {
            "table": table or f"t{seq}",
            "frame_seq": seq,
            "frame": list(size),
            "elements": [dict(e) for e in els],
        }
        if truncated:
            d["truncated"] = True
        return d

    def tbl(*els, **kw):
        return parse_table(pld(*els, **kw))

    def field(v):
        return {**FIELD, "value": v}

    def result(v):
        return {**RESULT, "value": v}

    def ran_dict(
        turn, verb, ok=True, asked=False, element=None, text="", keys=(), table=None
    ):
        return {
            "turn": turn,
            "verb": verb,
            "ok": ok,
            "asked": asked,
            "element": element,
            "text": text,
            "keys": list(keys),
            "table": table,
        }

    def to_rans(dicts):
        cache = {}
        out = []
        for d in dicts:
            t = None
            if d["table"] is not None:
                key = json.dumps(d["table"], sort_keys=True)
                if key not in cache:
                    cache[key] = parse_table(d["table"])
                t = cache[key]
            out.append(
                tp.Ran(
                    turn=d["turn"],
                    verb=d["verb"],
                    ok=d["ok"],
                    asked=d["asked"],
                    element=d["element"],
                    text=d["text"],
                    keys=tuple(d["keys"]),
                    table=t,
                )
            )
        return out

    BEFORE_P = pld(FIELD, SEARCH, RESULT, seq=1)
    TYPED_P = pld(field("Jev"), SEARCH, RESULT, seq=2)
    SEARCHED_P = pld(field("Jev"), SEARCH, result("Results for Jev"), seq=3)
    TASK = "Type Jev into the search field, then press the Search button."

    # words & steps
    word_cases = [
        {"text": s, "want": tp.words(s)}
        for s in [
            TASK,
            "Open the Actions menu and choose Archive.",
            "Straße & Café 2026!",
            "¿Cuál es el botón?",
            "look-up_item",
            "",
        ]
    ]
    step_cases = [
        {
            "tw": tp.words(s),
            "head": tp.steps(tp.words(s))[0],
            "steps": [[v, o] for v, o in tp.steps(tp.words(s))[1]],
        }
        for s in [
            TASK,
            "Open the Actions menu and choose Archive.",
            "In Safari, search for Jev",
            "Type Jev into the field and look it up.",
            "Press the Search button.",
            "Look up Jev and open the GitHub page.",
        ]
    ]
    all_ran_cases = [
        {"confirmed": c, "want": tp.all_ran(c)}
        for c in [
            ['type #1 "Jev" (ok)', "press #2 (ok)", "click 1 2 (ok, simulated)"],
            ['type #1 "Jev" (ok)', "press #2 (denied: risky)"],
            ['type #1 "Jev" (ok)', "press #2 (skipped: interrupted)"],
            ['type #1 "Jev" (ok)', "press #2 (refused: private mode)"],
            ['type #1 "Jev" (ok)', "press #2 (error: stale_target)"],
            [],
            ["ok line"],
            ["bad line"],
        ]
    ]
    risky_tasks = [
        "Send Jev a message saying hi.",
        "Delete the Jev search.",
        "Pay Jev's invoice.",
        "Sign in as Jev.",
        "Buy the Jev book.",
        "Keep sending Jev the report.",
        "Jev deletes the old search.",
        "Envoyer le message à Jev.",
        "Supprime la recherche Jev.",
        "Sende Jev die Nachricht.",
        "Elimina la búsqueda de Jev.",
        "Paga la factura de Jev.",
        "Apagar a pesquisa Jev.",
        "Inviare il messaggio a Jev.",
        "Share the Jev search.",
        "Quit Jev.",
        "Order the Jev book.",
        "Open the Actions menu and choose Archive.",
        "Type Jev into the search field, then press the Search button.",
        "Save the note.",
        "Download the report.",
        "Close the tab.",
        "Install the app.",
    ]
    risky_cases = [{"task": t, "want": tp.risky_task(t)} for t in risky_tasks]

    # submits_typing
    t_before = parse_table(BEFORE_P)
    typed_r = ran_dict(
        1, "el_type", element=t_before.get(1), text="Jev", table=BEFORE_P
    )
    pressed_r = ran_dict(1, "el_press", element=t_before.get(2), table=BEFORE_P)
    pressed_t2 = ran_dict(
        2, "el_press", element=parse_table(TYPED_P).get(2), table=TYPED_P
    )
    pressed_other = ran_dict(2, "el_press", element=SEND, table=TYPED_P)
    ret_r = ran_dict(1, "press", keys=("return",), table=BEFORE_P)
    esc_r = ran_dict(1, "press", keys=("escape",), table=BEFORE_P)
    tab_r = ran_dict(1, "press", keys=("tab",), table=BEFORE_P)
    down_r = ran_dict(1, "press", keys=("down",), table=BEFORE_P)
    submits_cases = [
        ([typed_r, pressed_r], 1),
        ([typed_r, pressed_t2], 2),
        ([typed_r, pressed_r, pressed_other], 2),
        ([typed_r, ret_r, pressed_other], 2),
        ([pressed_r], 1),
        ([pressed_r, typed_r, pressed_r], 1),
        ([typed_r, esc_r, pressed_t2], 2),
        ([typed_r, tab_r, pressed_t2], 2),
        ([typed_r, down_r, pressed_t2], 2),
    ]
    submits_typing_cases = [
        {"lines": ls, "acting_turn": at, "want": tp.submits_typing(to_rans(ls), at)}
        for ls, at in submits_cases
    ]

    # prove cases hitting every refusal reason + valid proof
    closed_p = pld(FIELD, SEARCH, RESULT, ACTIONS, OPENED, seq=1)
    menu_p = pld(FIELD, SEARCH, RESULT, ACTIONS, OPENED, ARCHIVE, seq=2)
    menu_done_p = pld(
        FIELD,
        SEARCH,
        RESULT,
        ACTIONS,
        {**OPENED, "value": "Archive from the menu"},
        seq=3,
    )
    t_closed = parse_table(closed_p)
    t_menu = parse_table(menu_p)
    menu_press1 = ran_dict(1, "el_press", element=t_closed.get(5), table=closed_p)
    menu_press2 = ran_dict(2, "el_press", element=t_menu.get(7), table=menu_p)
    menu_task = "Open the Actions menu and choose Archive."

    other_btn = {**SEND, "title": "Go", "id": "go-button"}
    other_before_p = pld(FIELD, SEARCH, RESULT, other_btn, seq=1)
    other_after_p = pld(
        field("Jev"), SEARCH, result("Results for Jev"), other_btn, seq=3
    )
    t_other_b = parse_table(other_before_p)

    no_layer_menu_p = pld(
        FIELD, SEARCH, RESULT, ACTIONS, OPENED, {**ARCHIVE, "layer": None}, seq=2
    )

    link = {
        "n": 5,
        "role": "AXLink",
        "title": "Jev result 1",
        "x": 4,
        "y": 76,
        "w": 60,
        "h": 10,
    }
    link_before_p = pld(field("Jev"), SEARCH, result("Results for Jev"), link, seq=2)
    link_after_p = pld(
        field("Jev"),
        SEARCH,
        result("Opened Jev result 1"),
        {**link, "title": "Back"},
        seq=3,
    )
    t_link_b = parse_table(link_before_p)

    bar_el = {
        "n": 1,
        "role": "AXTextField",
        "label": "Address and search bar",
        "x": 10,
        "y": 4,
        "w": 100,
        "h": 12,
    }
    tools = [
        {"n": 2, "role": "AXButton", "title": "Back", "x": 0, "y": 4, "w": 8, "h": 8},
        {
            "n": 3,
            "role": "AXButton",
            "title": "Forward",
            "x": 0,
            "y": 20,
            "w": 8,
            "h": 8,
        },
        {
            "n": 4,
            "role": "AXButton",
            "title": "Reload",
            "x": 0,
            "y": 36,
            "w": 8,
            "h": 8,
        },
    ]
    go_btn = {
        "n": 6,
        "role": "AXButton",
        "title": "Go",
        "x": 112,
        "y": 4,
        "w": 8,
        "h": 8,
    }
    gh_before_p = pld(bar_el, *tools, go_btn, seq=1)
    gh_after_p = pld(
        {**bar_el, "value": "jev"},
        *tools,
        go_btn,
        {
            "n": 5,
            "role": "AXLink",
            "title": "Jev (jev) · GitHub",
            "x": 10,
            "y": 40,
            "w": 100,
            "h": 12,
        },
        seq=3,
    )
    t_gh_b = parse_table(gh_before_p)

    side = [
        {
            "n": 1,
            "role": "AXRow",
            "title": "Downloads",
            "x": 0,
            "y": 10,
            "w": 30,
            "h": 8,
        },
        {
            "n": 2,
            "role": "AXRow",
            "title": "Documents",
            "x": 0,
            "y": 20,
            "w": 30,
            "h": 8,
        },
        {"n": 3, "role": "AXRow", "title": "Desktop", "x": 0, "y": 30, "w": 30, "h": 8},
    ]
    finder_b = pld(*side, seq=1)
    finder_a = pld(
        *side,
        {
            "n": 4,
            "role": "AXCell",
            "title": "report.pdf",
            "x": 40,
            "y": 10,
            "w": 40,
            "h": 8,
        },
        seq=3,
    )

    tab_el = {
        "n": 1,
        "role": "AXTab",
        "title": "Timer",
        "x": 0,
        "y": 4,
        "w": 30,
        "h": 8,
    }
    alarm_el = {
        "n": 2,
        "role": "AXTab",
        "title": "Alarm",
        "x": 40,
        "y": 4,
        "w": 30,
        "h": 8,
    }
    timer_b = pld(tab_el, alarm_el, seq=1)
    timer_a = pld(
        tab_el,
        alarm_el,
        {
            "n": 3,
            "role": "AXStaticText",
            "value": "0 minutes",
            "x": 0,
            "y": 20,
            "w": 60,
            "h": 8,
        },
        seq=3,
    )

    other_win = [
        {
            "n": 10 + i,
            "role": "AXButton",
            "title": f"B{i}",
            "x": 4 + 10 * i,
            "y": 4,
            "w": 8,
            "h": 8,
        }
        for i in range(4)
    ]

    prove_specs = [
        (
            "menu_valid_proof",
            menu_task,
            [menu_press1, menu_press2],
            3,
            menu_done_p,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "no_content_words",
            "Press the Search button.",
            [pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "risky_send",
            "Send Jev a message saying hi.",
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "risky_delete",
            "Delete the Jev search.",
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "risky_french",
            "Envoyer le message à Jev.",
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "risky_mild_save",
            "Save the Jev report.",
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "unclean_run",
            TASK,
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            False,
            True,
            True,
        ),
        (
            "task_changed",
            TASK,
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            False,
            True,
        ),
        (
            "decider_failed",
            TASK,
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            False,
        ),
        (
            "no_line_last_turn",
            TASK,
            [typed_r, pressed_r],
            3,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "turn_zero",
            TASK,
            [typed_r, pressed_r],
            0,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "asked_line",
            TASK,
            [
                typed_r,
                ran_dict(
                    1, "el_press", asked=True, element=t_before.get(2), table=BEFORE_P
                ),
            ],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "failed_line",
            TASK,
            [
                typed_r,
                ran_dict(
                    1, "el_press", ok=False, element=t_before.get(2), table=BEFORE_P
                ),
            ],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "click_verb",
            TASK,
            [typed_r, ran_dict(1, "click", table=BEFORE_P)],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "shortcut_press",
            TASK,
            [typed_r, ran_dict(1, "press", keys=("cmd", "s"), table=BEFORE_P)],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "open_verb",
            TASK,
            [typed_r, ran_dict(1, "open", table=BEFORE_P)],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "scroll_verb",
            TASK,
            [typed_r, ran_dict(1, "scroll", table=BEFORE_P)],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "drag_verb",
            TASK,
            [typed_r, ran_dict(1, "drag", table=BEFORE_P)],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "element_without_row",
            TASK,
            [typed_r, ran_dict(1, "el_press", element=None, table=BEFORE_P)],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "last_line_return",
            "Type Jev into the field and press Return.",
            [typed_r, ret_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "ended_on_typing",
            TASK,
            [typed_r],
            2,
            TYPED_P,
            {"seq": 2, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "last_line_link",
            "Open the Jev result 1 link.",
            [ran_dict(1, "el_press", element=t_link_b.get(5), table=link_before_p)],
            2,
            link_after_p,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "no_after_table",
            TASK,
            [typed_r, pressed_r],
            2,
            None,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        ("no_frame", TASK, [typed_r, pressed_r], 2, SEARCHED_P, None, True, True, True),
        (
            "small_after_table",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(
                field("Jev"), SEARCH, result("Results for Jev"), seq=3, size=(W // 2, H)
            ),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "truncated_after_table",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(field("Jev"), SEARCH, result("Results for Jev"), seq=3, truncated=True),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "older_after_table",
            TASK,
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 4, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "no_before_table",
            TASK,
            [
                ran_dict(1, "el_type", element=FIELD, text="Jev"),
                ran_dict(1, "el_press", element=SEARCH),
            ],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "same_table_not_reread",
            TASK,
            [typed_r, pressed_r],
            2,
            BEFORE_P,
            {"seq": 1, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "menu_open",
            menu_task,
            [menu_press1],
            2,
            menu_p,
            {"seq": 2, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "dialog_open",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(
                field("Jev"),
                SEARCH,
                result("Results for Jev"),
                {**SEND, "dialog": "Discard changes?"},
                seq=3,
            ),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "sheet_open",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(
                field("Jev"),
                SEARCH,
                result("Results for Jev"),
                {**SEND, "layer": "sheet"},
                seq=3,
            ),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "loading_row_en",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(
                field("Jev"),
                SEARCH,
                result("Results for Jev"),
                {**SEND, "title": None, "value": "Loading…"},
                seq=3,
            ),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "loading_row_thinking",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(
                field("Jev"),
                SEARCH,
                result("Results for Jev"),
                {**SEND, "title": None, "value": "Thinking"},
                seq=3,
            ),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "loading_row_fr",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(
                field("Jev"),
                SEARCH,
                result("Results for Jev"),
                {**SEND, "title": None, "value": "Chargement"},
                seq=3,
            ),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "loading_row_es",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(
                field("Jev"),
                SEARCH,
                result("Results for Jev"),
                {**SEND, "title": None, "value": "Cargando"},
                seq=3,
            ),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "window_changed",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(result("Results for Jev"), *other_win, seq=3),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "typed_field_lost_text",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(field("Je"), SEARCH, result("Results for Jev"), seq=3),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "named_control_unused",
            TASK,
            [
                ran_dict(
                    1,
                    "el_type",
                    element=t_other_b.get(1),
                    text="Jev",
                    table=other_before_p,
                ),
                ran_dict(1, "el_press", element=t_other_b.get(4), table=other_before_p),
            ],
            2,
            other_after_p,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "named_archive_unused",
            menu_task,
            [menu_press1],
            2,
            no_layer_menu_p,
            {"seq": 2, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "step_names_nothing",
            "Type Jev into the field and look it up.",
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "step_not_acted_github",
            "Look up Jev and open the GitHub page.",
            [
                ran_dict(
                    1, "el_type", element=t_gh_b.get(1), text="jev", table=gh_before_p
                ),
                ran_dict(1, "el_press", element=t_gh_b.get(6), table=gh_before_p),
            ],
            2,
            gh_after_p,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "step_not_acted_finder",
            "Open Downloads and select the PDF.",
            [
                ran_dict(
                    1, "el_press", element=parse_table(finder_b).get(1), table=finder_b
                )
            ],
            2,
            finder_a,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "missing_word_second",
            "Search for Jev, then open the second result.",
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "missing_word_flight",
            "Find the cheapest flight to Jev.",
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "missing_number_timer",
            "Set the timer to 5 minutes.",
            [
                ran_dict(
                    1, "el_press", element=parse_table(timer_b).get(1), table=timer_b
                )
            ],
            2,
            timer_a,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "only_agent_rows_changed",
            TASK,
            [typed_r, pressed_r],
            2,
            pld(field("Jev"), {**SEARCH, "value": "pressed"}, RESULT, seq=3),
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "press_after_typing_same_turn",
            TASK,
            [typed_r, pressed_r],
            2,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "press_after_typing_next_turn",
            TASK,
            [typed_r, pressed_t2],
            3,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "press_after_escape_after_typing",
            TASK,
            [typed_r, esc_r, pressed_t2],
            3,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "press_after_tab_after_typing",
            TASK,
            [typed_r, tab_r, pressed_t2],
            3,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
        (
            "press_after_down_after_typing",
            TASK,
            [typed_r, down_r, pressed_t2],
            3,
            SEARCHED_P,
            {"seq": 3, "width": W, "height": H},
            True,
            True,
            True,
        ),
    ]
    prove_cases = []
    for (
        name,
        task,
        lines_d,
        turn,
        after_p,
        fr_d,
        clean,
        same,
        decider_ok,
    ) in prove_specs:
        after = parse_table(after_p) if after_p is not None else None
        fr = SimpleNamespace(**fr_d) if fr_d is not None else None
        want = tp.prove(
            task,
            to_rans(lines_d),
            turn,
            after,
            fr,
            clean=clean,
            same_task=same,
            decider_ok=decider_ok,
        )
        prove_cases.append(
            {
                "name": name,
                "task": task,
                "lines": lines_d,
                "turn": turn,
                "after": after_p,
                "frame": fr_d,
                "clean": clean,
                "same_task": same,
                "decider_ok": decider_ok,
                "want": want,
            }
        )

    # Record.note transitions
    rec = tp.Record()
    cmd_el = parse_cmd("press #2", table=BEFORE_P)
    rec_steps = [
        (1, "press #2", BEFORE_P, False, None, "a"),
        (2, "press #2", BEFORE_P, True, None, "a"),
        (2, "press #2", BEFORE_P, False, None, "a changed"),
        (1, "press #2", BEFORE_P, False, "boom", "b"),
    ]
    record_cases = []
    for turn, line, tbl_p, asked, err, task in rec_steps:
        c = parse_cmd(line, table=tbl_p)
        v = SimpleNamespace(confirmed=asked, force=False)
        rec.note(turn, c, v, err, parse_table(tbl_p), task)
        record_cases.append(
            {
                "turn": turn,
                "line": line,
                "table": tbl_p,
                "asked": asked,
                "error": err,
                "task": task,
                "want_len": len(rec.lines),
                "want_changed": rec.changed,
                "want_same_a": rec.same_task("a"),
                "want_same_b": rec.same_task("b"),
                "want_last_ok": rec.lines[-1].ok,
                "want_last_asked": rec.lines[-1].asked,
            }
        )

    return {
        "words": word_cases,
        "steps": step_cases,
        "all_ran": all_ran_cases,
        "risky_task": risky_cases,
        "submits_typing": submits_typing_cases,
        "prove": prove_cases,
        "record": record_cases,
    }


def record_first_press():
    W, H = 1280, 831
    FIELD = {
        "n": 1,
        "role": "AXTextField",
        "placeholder": "Search",
        "x": 40,
        "y": 120,
        "w": 600,
        "h": 40,
    }
    SEARCH = {
        "n": 2,
        "role": "AXButton",
        "title": "Search",
        "x": 660,
        "y": 120,
        "w": 120,
        "h": 40,
    }
    ACTIONS = {
        "n": 3,
        "role": "AXButton",
        "title": "Actions",
        "x": 660,
        "y": 400,
        "w": 120,
        "h": 40,
    }
    DELETE = {
        "n": 4,
        "role": "AXButton",
        "title": "Delete",
        "x": 660,
        "y": 460,
        "w": 120,
        "h": 40,
    }
    OFF = {**ACTIONS, "n": 5, "title": "Archive", "enabled": False}
    UNNAMED = {"n": 6, "role": "AXButton", "x": 0, "y": 0, "w": 10, "h": 10}
    SEARCH_ALL = {**SEARCH, "n": 7, "title": "Search all"}
    RUST_BTN = {
        "n": 8,
        "role": "button",
        "label": "Export report",
        "x": 10,
        "y": 10,
        "w": 40,
        "h": 20,
    }
    CHECKBOX = {
        "n": 9,
        "role": "checkbox",
        "title": "Remember me",
        "x": 10,
        "y": 40,
        "w": 40,
        "h": 20,
    }
    UNICODE_BTN = {
        "n": 10,
        "role": "AXMenuItem",
        "title": "Straße Café",
        "x": 10,
        "y": 70,
        "w": 40,
        "h": 20,
    }
    HELP_ONLY = {
        "n": 11,
        "role": "AXLink",
        "help": "Read docs",
        "x": 10,
        "y": 100,
        "w": 40,
        "h": 20,
    }
    MANY = [{**SEARCH, "n": n, "title": f"B{n}", "y": 4 * n} for n in range(1, 40)]

    def pld(*els):
        return {
            "table": "e1",
            "frame_seq": 1,
            "frame": [W, H],
            "elements": [dict(e) for e in els],
        }

    word_cases = [
        {"text": t, "want": sorted(fp.words(t))}
        for t in [
            "Open the Actions menu and choose Archive.",
            "The menu of this app.",
            "Straße & Café 123!",
            "Type Jev, then press the Search button.",
            "",
            "a an the to of in on for and or my this that it is be",
        ]
    ]

    cand_tables = [
        pld(FIELD, SEARCH, ACTIONS, OFF, UNNAMED),
        pld(*MANY),
        pld(RUST_BTN, CHECKBOX, UNICODE_BTN, HELP_ONLY, DELETE),
        pld(),
    ]
    cand_cases = [
        {"table": t, "want_ids": [n for n, _ in fp.candidates(parse_table(t))]}
        for t in cand_tables
    ]

    guess_specs = [
        ("Open the Actions menu and choose Archive.", pld(FIELD, SEARCH, ACTIONS)),
        ("Type Jev, then press the Search button.", pld(FIELD, SEARCH, ACTIONS)),
        ("Open the settings.", pld(SEARCH, ACTIONS, SEARCH_ALL)),
        ("Search for Jev.", pld(SEARCH, ACTIONS, SEARCH_ALL)),
        ("The menu of this app.", pld(ACTIONS)),
        ("Search all items", pld(SEARCH, SEARCH_ALL)),
        ("Export the monthly report", pld(SEARCH, RUST_BTN, CHECKBOX)),
        ("Toggle Remember me", pld(RUST_BTN, CHECKBOX, DELETE)),
        ("Open Straße Café menu", pld(RUST_BTN, UNICODE_BTN)),
        ("Open STRASSE Café menu", pld(RUST_BTN, UNICODE_BTN)),  # lower() != casefold()
        ("Click Read docs link", pld(HELP_ONLY, ACTIONS)),
        ("Delete the file", pld(ACTIONS, DELETE)),
        ("Do nothing", pld()),
        ("Click Search", pld(FIELD, SEARCH)),
        ("Open B24", pld(*MANY)),
        ("Open B25", pld(*MANY)),  # past MAX_CANDIDATES
    ]
    guess_cases = []
    for task, t in guess_specs:
        cands = fp.candidates(parse_table(t))
        guess_cases.append({"task": task, "table": t, "want": fp.guess(task, cands)})

    return {"words": word_cases, "candidates": cand_cases, "guess": guess_cases}


def main():
    out = {
        "sends": record_sends(),
        "settle": record_settle(),
        "table_proof": record_table_proof(),
        "first_press": record_first_press(),
    }
    dest = Path(sys.argv[1])
    dest.write_text(
        json.dumps(out, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    s = out["sends"]
    st = out["settle"]
    tp_out = out["table_proof"]
    fp_out = out["first_press"]
    print(
        f"sends: {len(s['show_task'])} show_task, {len(s['fields'])} fields, "
        f"{len(s['norm_send'])} norm_send, {len(s['draw_only_done'])} draw_only_done, "
        f"{len(s['single'])} single, {len(s['traces'])} traces, 1 carry"
    )
    print(
        f"settle: {len(st['shows_after'])} shows_after, {len(st['real_changes'])} real_changes, "
        f"{len(st['local_look'])} local_look, {len(st['plan'])} plan, "
        f"{len(st['may_end_early'])} may_end_early, {len(st['wait_reason'])} wait_reason, "
        f"{len(st['replays'])} replays"
    )
    print(
        f"table_proof: {len(tp_out['words'])} words, {len(tp_out['steps'])} steps, "
        f"{len(tp_out['all_ran'])} all_ran, {len(tp_out['risky_task'])} risky, "
        f"{len(tp_out['submits_typing'])} submits, {len(tp_out['prove'])} prove, "
        f"{len(tp_out['record'])} record"
    )
    print(
        f"first_press: {len(fp_out['words'])} words, {len(fp_out['candidates'])} candidates, "
        f"{len(fp_out['guess'])} guess"
    )


if __name__ == "__main__":
    main()
