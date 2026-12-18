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

"""Records the pinned Python Freefall safety gate on element-aware lines.

One SafetyGate (the fake decider, dry-run) per case: a line parsed against an
element table, with the targets the brain would plan for it (the element
under a click, the focused element for Space or Return), the keys held and
the app keys go to. The verdict (action, reason, risk, fast path) comes from
`assess` then `finalize`, in command order, as a session checks a line.

    /tmp/ff/bin/python -I record_element_gate.py element_gate_cases.json
"""

import asyncio
import json
import sys
from pathlib import Path

from freefall.commands import Command, parse_line
from freefall.decide.fake import FakeDecider
from freefall.elements import parse_table
from freefall.safety.gate import SafetyGate

OUT = Path(sys.argv[1])


def el(n, role, x, y, w, h, **kw):
    return {"n": n, "role": role, "x": x, "y": y, "w": w, "h": h} | kw


DLG = 'Delete "Report 12"? This cannot be undone.'
NAMES = [
    "Search",
    "Name",
    "First name",
    "Notes title",
    "City",
    "Email",
    "Password",
    "Card number",
    "Digit 1",
    "Ѕearch",
    "Поиск",
    "Имя",
    "検索",
    "名前",
    "Αναζήτηση",
    "send message",
    "Comment",
    "Kartennummer",
    "Bestätigungscode",
    "x",
    "",
    "Search​",
    "Titel",
    "Nom",
    "Nombre",
    "Código postal",
    "Ville",
    "Notes 2",
    "Step 3",
    "Notes \u0662",
]
els = [
    el(1, "AXButton", 0, 0, 10, 10, title="Delete"),
    el(2, "AXButton", 10, 0, 10, 10, title="Send"),
    el(3, "AXButton", 20, 0, 10, 10, title="Save"),
    el(4, "AXButton", 30, 0, 10, 10, id="trash-button"),
    el(5, "AXButton", 40, 0, 10, 10, help="Move to Trash"),
    el(6, "AXButton", 50, 0, 10, 10, ancestor="Delete conversation"),
    el(7, "AXButton", 60, 0, 10, 10, title="OK", dialog=DLG),
    el(8, "AXButton", 70, 0, 10, 10, title="Cancel", dialog=DLG),
    el(9, "AXButton", 80, 0, 10, 10, title="Abbrechen", dialog=DLG),
    el(
        10,
        "AXButton",
        90,
        0,
        10,
        10,
        title="Don't Save",
        dialog="Save changes to Report?",
    ),
    el(
        11,
        "AXButton",
        100,
        0,
        10,
        10,
        title="Cancel subscription",
        dialog="Manage plan",
    ),
    el(12, "AXButton", 110, 0, 10, 10, title="Rename", dialog="Rename file"),
    el(13, "AXButton", 120, 0, 10, 10, title="Löschen"),
    el(14, "AXButton", 130, 0, 10, 10, title="Отправить"),
    el(15, "AXButton", 140, 0, 10, 10, title="送信"),
    el(16, "AXTextField", 0, 10, 10, 10, title="Message"),
    el(17, "AXSearchField", 10, 10, 10, 10, placeholder="Search"),
    el(18, "AXTextField", 20, 10, 10, 10, id="urlbar-input"),
    el(19, "AXTextField", 30, 10, 10, 10, title="Address and search bar"),
    el(20, "AXTextField", 40, 10, 10, 10, title="Email address"),
    el(21, "AXTextArea", 50, 10, 10, 10, label="Note body"),
    el(22, "AXTextArea", 60, 10, 10, 10, label="Source Editor"),
    el(23, "AXTextArea", 70, 10, 10, 10, label="Chat input"),
    el(24, "AXTextArea", 80, 10, 10, 10, label="Terminal 1"),
    el(25, "AXComboBox", 90, 10, 10, 10, title="Country"),
    el(26, "AXTextField", 100, 10, 10, 10, title="Search", dialog="Find in page"),
    el(27, "AXCheckBox", 110, 10, 10, 10, title="Remember me"),
    el(28, "AXLink", 120, 10, 10, 10, title="Buy now"),
    el(29, "AXTextArea", 130, 10, 10, 10, label="Editor content; main.rs"),
    el(
        30,
        "AXTextArea",
        140,
        10,
        10,
        10,
        label="Editor content",
        ancestor="Copilot chat",
    ),
] + [
    el(40 + i, "AXTextField", (i % 15) * 10, 20 + (i // 15) * 10, 10, 10, title=nm)
    if nm
    else el(
        40 + i,
        "AXTextField",
        (i % 15) * 10,
        20 + (i // 15) * 10,
        10,
        10,
        ancestor="Form",
    )
    for i, nm in enumerate(NAMES)
]
TABLE = {"table": "g1", "frame_seq": 1, "frame": [150, 60], "elements": els}
APPS = [None, "com.apple.notes", "com.microsoft.vscode", "com.tinyspeck.slackmacgap"]


def by_n(n):
    return next(e for e in els if e["n"] == n)


CASES = []
for e in els:
    n = e["n"]
    CASES.append({"line": f"press #{n}"})
    CASES.append({"line": f'type #{n} "hello"'})
    CASES.append({"line": f'type #{n} "hello world"'})
    CASES.append({"line": f"focus #{n}"})
    cx, cy = e["x"] + e["w"] // 2, e["y"] + e["h"] // 2
    CASES.append({"line": f"click {cx} {cy}", "targets": [n]})
for n in (16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 29, 30, 2, 1):
    for app in APPS:
        CASES.append({"line": "press return", "targets": [n], "app": app})
    CASES.append(
        {"line": "press shift+return", "targets": [n], "app": "com.apple.notes"}
    )
    CASES.append({"line": "press space", "targets": [n]})
    CASES.append({"line": 'type "two words"', "targets": [n]})
CASES += [
    {"line": "press return", "targets": []},
    {"line": "press return", "targets": [16, 17]},
    {"line": 'type #17 "hello"', "held": ["shift"]},
    {"line": 'type #17 "a\\tb"'},
    {"line": 'type #17 "a\\nb"'},
    {"line": "press #17", "held": ["mouse"]},
    {"line": 'type #17 "hello"', "before": ["hold cmd"]},
    {"line": "drag 5 5 15 5", "targets": [2]},
    {"line": 'type "x\\ty z"', "targets": [17]},
]


async def main():
    table = parse_table(TABLE)
    out = []
    for c in CASES:
        gate = SafetyGate(FakeDecider(), platform="macos")
        for b in c.get("before", []):
            await gate.check(parse_line(b, width=150, height=60))
        cmd = parse_line(c["line"], width=150, height=60, elements=table)
        if not isinstance(cmd, Command):
            out.append(c | {"parsed": False, "reason": getattr(cmd, "reason", None)})
            continue
        targets = [table.get(n) for n in c.get("targets", [])]
        v = await gate.assess(
            cmd,
            None,
            "Task: tidy up\nRecent: ",
            targets=targets,
            held=c.get("held", []),
            app=c.get("app"),
        )
        v = await gate.finalize(cmd, v)
        out.append(
            c
            | {
                "parsed": True,
                "verb": cmd.verb,
                "action": v.action,
                "reason": v.reason,
                "risk": v.risk,
                "fast": v.fast,
            }
        )
    OUT.write_text(
        json.dumps({"table": TABLE, "cases": out}, indent=1, ensure_ascii=False) + "\n"
    )
    from collections import Counter

    print(len(out), Counter((o.get("action"), o.get("fast")) for o in out))
    for o in out:
        if o.get("fast") or (o.get("reason") or "").startswith(
            ("target", "the focused element is ")
        ):
            pass
    for o in out[:0]:
        print(o)


asyncio.run(main())
