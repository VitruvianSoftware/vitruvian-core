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

"""Records the pinned Python Freefall routines (freefall/tasks/routines.py,
freefall/server/routines.py): how names compare, search words, goals, search
fields, reading steps, routines and a client's catalog, matching "run <name>",
resolving steps against an element table, recording a task's lines, and the
handoff hint. No API key or proxy is set while it runs.

    /tmp/ff/bin/python -I record_routines.py routines.json
"""

import json
import os
import sys
from pathlib import Path

for k in list(os.environ):
    if k.endswith(("_API_KEY", "_TOKEN", "_SECRET", "_KEY")) or k.lower().endswith(
        "_proxy"
    ):
        del os.environ[k]

from freefall.commands import Command, parse_line  # noqa: E402
from freefall.elements import ElementStore  # noqa: E402
from freefall.server import routines as server_routines  # noqa: E402
from freefall.tasks import routines as R  # noqa: E402


def el(n, role, title=None, **kw):
    d = {"n": n, "role": role, "x": 10 * n, "y": 20, "w": 30, "h": 16}
    if title is not None:
        d["title"] = title
    d.update(kw)
    return d


ELEMENTS = [
    el(1, "AXButton", "Send"),
    el(2, "AXSearchField", "Search messages"),
    el(3, "AXButton", "Archive"),
    el(4, "AXButton", "Archive"),  # duplicate label
    el(5, "AXButton", "Delete", enabled=False),
    el(6, "AXButton", "OK", dialog="Delete forever?"),
    el(7, "AXTextField", "Subject"),
    el(8, "AXStaticText", "Inbox"),
    el(9, "AXLink", "Help"),
    el(10, "AXTextField", "Password"),
    el(11, "AXTextField", "Find people"),
    el(12, "AXCheckBox", "Remember me"),
    el(13, "AXButton", ""),
    el(14, "AXMenuItem", "Mark as Read"),
    el(15, "AXSearchField", None, placeholder="Search"),
]


def table(elements=ELEMENTS, truncated=False, table_id="t1"):
    store = ElementStore()
    data = {
        "table": table_id,
        "frame_seq": 17,
        "frame": [640, 400],
        "elements": elements,
    }
    if truncated:
        data["truncated"] = True
    store.receive(data)
    return store.latest, data


TABLE, TABLE_WIRE = table()
TRUNC, TRUNC_WIRE = table(truncated=True, table_id="t2")

KEYS = [
    "run inbox",
    "Run  Inbox ",
    "RUN INBOX.",
    "Straße",
    "run",
    "",
    "   ",
    "İstanbul",
    "run\tMorning\nmail",
]

REQUEST = "search invoices then archive the first one"
WORDS = [
    (REQUEST, 2),
    (REQUEST, 1),
    (REQUEST, 7),
    (REQUEST, 0),
    (REQUEST, 8),
    (REQUEST, -1),
    (REQUEST, True),
    (REQUEST, 2.0),
    (REQUEST, None),
    (REQUEST, "2"),
    ("find café menus", 2),
    ("find abc123 now", 2),
    ("find x" + "a" * 45, 2),
    ("find иван", 2),
    ("find " + "ab" * 20 + " now", 2),
    ("find " + "ab" * 20 + "a now", 2),
    ("find pass​word", 2),
    ("find password", 2),
    ("find O'Brien", 2),
    ("find été", 2),
]

GOALS = [
    (REQUEST, "Mail"),
    ("", "Mail"),
    ("   ", "Mail"),
    (REQUEST, ""),
    ("x" * 512, "Mail"),
    ("x" * 513, "Mail"),
    (REQUEST, "M" * 256),
    (REQUEST, "M" * 257),
    ("type my password", "Mail"),
    ("enter the PIN", "Mail"),
    ("line\nbreak", "Mail"),
    ("use key sk-proj-abcdefghijklmnopqrstuvwxyz0123456789ABCD", "Mail"),
    ("open https://user:hunter22@example.com", "Mail"),
    ("tidy the inbox", "Mail​"),
    ("change my mot de passe", "Mail"),
    ("archive receipts", "com.apple.mail"),
    # Only redaction refuses these: no password word, a token or credential shape.
    ("tidy https://a:b@example.com", "Mail"),
    (
        "archive receipts",
        "Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdefghijklmnop",
    ),
]

FIELDS = [e for e in ELEMENTS] + [
    {"role": "AXSearchField", "title": "Find"},
    {"role": "AXTextField", "title": "Search"},
    {"role": "AXTextField", "title": "SEARCH ALL"},
    {"role": "AXTextField", "title": "Recherche"},
    {"role": "AXTextField", "subrole": "AXSecureTextField", "title": "Search"},
    {"role": "AXSearchField", "title": "Search", "dialog": "Find"},
    {"role": "AXSearchField", "title": "Search 2fa"},
    {"role": "AXTextField", "title": "ſearch"},
]

STEPS = [
    {"action": "plan"},
    {"action": "press", "role": "AXButton", "label": "Send"},
    {"action": "focus", "role": "AXTextField", "label": "Subject"},
    {"action": "type", "role": "AXSearchField", "label": "Search messages", "word": 2},
    {"action": "type", "role": "AXSearchField", "label": "Search messages", "word": 3},
    {"action": "type", "role": "AXSearchField", "label": "Search messages"},
    {
        "action": "type",
        "role": "AXSearchField",
        "label": "Search messages",
        "word": True,
    },
    {"action": "type", "role": "AXTextField", "label": "Subject", "word": 2},
    {"action": "type", "role": "AXTextField", "label": "Search", "word": 2},
    {"action": "press", "role": "AXButton", "label": "Send", "word": 2},
    {"action": "press", "role": "AXButton", "label": "Send", "extra": 1},
    {"action": "press", "role": "AXStaticText", "label": "Inbox"},
    {"action": "click", "role": "AXButton", "label": "Send"},
    {"action": "press", "role": "AXButton", "label": ""},
    {"action": "press", "role": "AXButton", "label": " "},
    {"action": "press", "role": "AXButton", "label": "x" * 200},
    {"action": "press", "role": "AXButton", "label": "x" * 201},
    {"action": "press", "role": "AXButton", "label": "a\nb"},
    {"action": "press", "role": "AXButton"},
    {"action": "press", "label": "Send"},
    {"action": "plan", "role": "AXButton", "label": "Send"},
    {"action": "plan", "extra": True},
    {"action": "press", "role": "AXButton", "label": 5},
    ["press"],
    "plan",
    None,
    {
        "action": "press",
        "role": "AXButton",
        "label": "token ghp_abcdefghijklmnopqrstuvwxyz0123456789",
    },
    {
        "action": "press",
        "role": "AXButton",
        "label": "Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdefghijklmnop",
    },
    {"action": "press", "role": "AXLink", "label": "https://a:b@example.com"},
]

GOOD_PLAN = {
    "request": REQUEST,
    "target": "Mail",
    "steps": [
        {
            "action": "type",
            "role": "AXSearchField",
            "label": "Search messages",
            "word": 2,
        },
        {"action": "press", "role": "AXButton", "label": "Send"},
        {"action": "plan"},
    ],
}
ROUTINES = [
    GOOD_PLAN,
    {**GOOD_PLAN, "extra": 1},
    {k: v for k, v in GOOD_PLAN.items() if k != "target"},
    {**GOOD_PLAN, "steps": []},
    {**GOOD_PLAN, "steps": [{"action": "plan"}] * 40},
    {**GOOD_PLAN, "steps": [{"action": "plan"}] * 41},
    {**GOOD_PLAN, "steps": {"action": "plan"}},
    {**GOOD_PLAN, "request": "type my password"},
    {**GOOD_PLAN, "request": 5},
    {**GOOD_PLAN, "target": ""},
    {
        **GOOD_PLAN,
        "steps": [
            {"action": "press", "role": "AXButton", "label": "Send"},
            {"action": "bogus"},
        ],
    },
    {**GOOD_PLAN, "request": "archive it", "steps": [GOOD_PLAN["steps"][0]]},
    [],
    "plan",
]


def named(name, plan=GOOD_PLAN):
    return {"name": name, "plan": plan}


CATALOGS = [
    {"routines": []},
    {"routines": [named("Inbox"), named("morning mail")]},
    {"routines": [named("Inbox"), named("INBOX ")]},
    {"routines": [named("x" * 80)]},
    {"routines": [named("x" * 81)]},
    {"routines": [named("")]},
    {"routines": [named("   ")]},
    {"routines": [named("tab\there")]},
    {"routines": [named(f"r{i}") for i in range(32)]},
    {"routines": [named(f"r{i}") for i in range(33)]},
    {"routines": [{"name": "a"}]},
    {"routines": [{"name": "a", "plan": GOOD_PLAN, "x": 1}]},
    {"routines": [named(5)]},
    {"routines": [named("ok"), named("bad", {**GOOD_PLAN, "steps": []})]},
    {"routines": "x"},
    {},
    {"routines": [named("Straße"), named("strasse")]},
    {"routines": [named("Inbox."), named("Inbox")]},
]

MATCH_CATALOG = {
    "routines": [named("Inbox"), named("morning mail"), named("v2."), named("v2")]
}
MATCHES = [
    ("run inbox", False),
    ("Run  INBOX", False),
    ("run inbox.", False),
    ("run inbox.", True),
    ("run inbox", True),
    ("run morning mail.", False),
    ("run morning  mail", False),
    ("inbox", False),
    ("please run inbox", False),
    ("run", False),
    ("run ", False),
    ("run v2.", False),
    ("run v2..", False),
    ("run v2", True),
    ("run v2.", True),
    ("runinbox", False),
    ("RUN\tinbox", False),
]

RESOLVE_STEPS = [
    {"action": "press", "role": "AXButton", "label": "Send"},
    {"action": "press", "role": "AXButton", "label": "Archive"},
    {"action": "press", "role": "AXButton", "label": "Delete"},
    {"action": "press", "role": "AXButton", "label": "OK"},
    {"action": "press", "role": "AXButton", "label": "Nope"},
    {"action": "focus", "role": "AXTextField", "label": "Subject"},
    {"action": "type", "role": "AXSearchField", "label": "Search messages", "word": 2},
    {"action": "type", "role": "AXSearchField", "label": "Search", "word": 2},
    {"action": "press", "role": "AXLink", "label": "Help"},
    {"action": "press", "role": "AXMenuItem", "label": "Mark as Read"},
    {"action": "plan"},
]

# Each run: (lines, hit element numbers or None per line, request).
RECORDINGS = [
    (["click 15 28", "press #1", "focus #7"], [1, None, None], REQUEST),
    (['type #2 "invoices"', "press #3"], [None, None], REQUEST),
    (['type #2 "bills"'], [None], REQUEST),
    (['type #7 "invoices"'], [None], REQUEST),
    (['type "hello"'], [None], REQUEST),
    (["press cmd+n", "scroll 50 50 0 -3", "press #1"], [None, 5, None], REQUEST),
    (["click 95 28 right", "double 95 28", "click 95 28"], [9, 9, 9], REQUEST),
    (["click 85 28"], [8], REQUEST),
    (["click 65 28"], [6], REQUEST),
    (["click 300 300"], [None], REQUEST),
    (["drag 10 28 120 28"], [1], REQUEST),
    (
        ['open "Mail"', "copy 0 0 10 10", 'note "x"', 'say "hi"', "wait 1"],
        [None, None, None, None, None],
        REQUEST,
    ),
    (["press #1"] * 41, [None] * 41, REQUEST),
    (["press #1"], [None], "type my password into it"),
    (["press #13"], [None], REQUEST),
    (["press #14"], [None], REQUEST),
    (['type #2 "search"'], [None], REQUEST),
    (['type #15 "invoices"'], [None], REQUEST),
]


def payload_or_err(fn):
    try:
        r = fn()
    except ValueError:
        return "err"
    return r


def main():
    out = {"table": TABLE_WIRE, "truncated_table": TRUNC_WIRE, "request": REQUEST}
    out["keys"] = [[k, server_routines._key(k)] for k in KEYS]
    out["words"] = [
        [r, i, payload_or_err(lambda r=r, i=i: R._word(r, i))] for r, i in WORDS
    ]
    out["goals"] = [[r, t, R._valid_goal(r, t)] for r, t in GOALS]
    out["fields"] = [[f, R._search_field(f)] for f in FIELDS]
    out["steps"] = [
        [s, payload_or_err(lambda s=s: R.Step.read(s, REQUEST).payload())]
        for s in STEPS
    ]
    out["routines"] = [
        [r, payload_or_err(lambda r=r: R.Routine.read(r).payload())] for r in ROUTINES
    ]
    out["catalogs"] = [
        [
            c,
            payload_or_err(
                lambda c=c: {
                    k: v.payload() for k, v in server_routines.catalog(c).items()
                }
            ),
        ]
        for c in CATALOGS
    ]
    cat = server_routines.catalog(MATCH_CATALOG)
    out["match_catalog"] = MATCH_CATALOG
    out["matches"] = [
        [t, e, (m.payload() if (m := server_routines.match(cat, t, exact=e)) else None)]
        for t, e in MATCHES
    ]
    res = []
    for s in RESOLVE_STEPS:
        step = R.Step.read(s, REQUEST)
        for name, tbl in (("full", TABLE), ("truncated", TRUNC)):
            cmd = step.resolve(tbl, REQUEST)
            res.append(
                [s, name, None if cmd is None else {"verb": cmd.verb, "raw": cmd.raw}]
            )
    out["resolves"] = res
    recs = []
    for lines, hits, request in RECORDINGS:
        rec = R.Recording(request, "Mail")
        for line, hit in zip(lines, hits):
            cmd = parse_line(line, width=640, height=400, elements=TABLE)
            assert isinstance(cmd, Command), (line, cmd)
            rec.acknowledge(cmd, None if hit is None else TABLE.elements[hit])
        recs.append(
            {
                "lines": lines,
                "hits": hits,
                "request": request,
                "steps": [s.payload() for s in rec.steps],
                "eligible": rec.eligible,
                "done": (c.payload() if (c := rec.candidate("done")) else None),
                "stopped": (c.payload() if (c := rec.candidate("stopped")) else None),
            }
        )
    out["recordings"] = recs
    routine = R.Routine.read(
        {
            **GOOD_PLAN,
            "steps": GOOD_PLAN["steps"]
            + [{"action": "press", "role": "AXButton", "label": 'It\'s "done"'}],
        }
    )

    class B:  # what handoff reads: the replay's timings, errors marked
        def __init__(self, errors):
            self.timings = [
                type("T", (), {"extra": ({"error": e} if e else {})})() for e in errors
            ]

    out["handoffs"] = [
        [errs, server_routines.handoff(B(errs), routine)]
        for errs in (
            [],
            [None],
            [None, None],
            [None, "stale_target"],
            [None, None, None],
        )
    ]
    out["handoff_routine"] = routine.payload()
    Path(sys.argv[1]).write_text(json.dumps(out, ensure_ascii=False, indent=1) + "\n")
    print({k: len(v) for k, v in out.items() if isinstance(v, list)})


if __name__ == "__main__":
    main()
