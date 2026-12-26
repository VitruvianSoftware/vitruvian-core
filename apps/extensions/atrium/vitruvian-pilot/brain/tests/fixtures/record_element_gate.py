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
from freefall.decide.local import LocalDecider
from freefall.elements import parse_table
from freefall.safety.gate import REPORTED_FOCUS, SafetyGate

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


EXTRA_CASES = []


def _add_extra(
    line,
    elements=(),
    *,
    platform="macos",
    confirmations=False,
    decider="fake",
    fast_path=True,
    request=None,
    app=None,
    target_app=None,
    context="",
    screen=None,
    offscreen=(),
    focus=(),
    targets=None,
    under="",
    blind="",
    untasked=False,
    held=(),
    before=(),
):
    EXTRA_CASES.append(
        {
            "platform": platform,
            "confirmations": confirmations,
            "decider": decider,
            "fast_path": fast_path,
            "request": request,
            "app": app,
            "target_app": target_app,
            "context": context,
            "elements": list(elements),
            "screen": list(elements) if screen is None else list(screen),
            "offscreen": list(offscreen),
            "focus": list(focus),
            "targets": targets,
            "under": under,
            "blind": blind,
            "untasked": untasked,
            "held": list(held),
            "before": list(before),
            "line": line,
        }
    )


def _build_extra():
    e = lambda n, role, title="", x=4, y=2, w=40, h=6, **kw: (
        {"n": n, "role": role, "x": x, "y": y + 8 * n, "w": w, "h": h}
        | ({"title": title} if title else {})
        | kw
    )
    row = lambda d: {k: v for k, v in d.items() if k != "n"}
    # always_ask: credentials, signatures, payments, Hinglish
    for role, title, act in [
        ("AXTextField", "Username", 'type #1 "sam"'),
        ("AXTextField", "Password", 'type #1 "secret"'),
        ("AXTextField", "Contraseña", 'type #1 "secret"'),
        ("AXTextField", "Verification code", 'type #1 "483920"'),
        ("AXButton", "Sign in", "press #1"),
        ("AXButton", "Anmelden", "press #1"),
        ("AXButton", "Sign", "press #1"),
        ("AXButton", "Adopt and sign", "press #1"),
        ("AXButton", "Pay now", "press #1"),
        ("AXButton", "Buy now", "press #1"),
        ("AXButton", "Place your order", "press #1"),
        ("AXButton", "Abhi kharidein", "press #1"),
        ("AXButton", "Bhugtan karein", "press #1"),
        ("AXButton", "Order karein", "press #1"),
        ("AXButton", "Alphabetical order karo", "press #1"),
        ("AXButton", "Sign up", "press #1"),
        ("AXButton", "Pin message", "press #1"),
        ("AXButton", "Forgot password?", "press #1"),
        ("AXButton", "Show password", "press #1"),
        ("AXButton", "Checkout branch", "press #1"),
        ("AXCell", "Password", "press #1"),
        ("AXLink", "Payment methods", "press #1"),
        ("AXLink", "Login Items", "press #1"),
        ("AXLink", "Buy now", "press #1"),
        ("AXTextField", "Search payments", 'type #1 "rent"'),
        ("AXTextField", "Card number", 'type #1 "4111"'),
        ("AXTextField", "Card number", "press #1"),  # clicking focuses only
    ]:
        _add_extra(act, [e(1, role, title)])
    # password field by role/flag
    pw = {"role": "AXSecureTextField", "title": ""}
    _add_extra('type "hunter2"', [], targets=[pw])
    _add_extra("press return", [], targets=[pw])
    _add_extra(
        'type "hunter2"', [], targets=[{"role": "field", "title": "", "secure": True}]
    )
    # drawing in a signature task vs ordinary task
    _add_extra("drag 10 10 60 40", [], context="Task: sign the lease for Alex")
    _add_extra("hold mouse", [], context="Task: draw my signature on the form")
    _add_extra("drag 10 10 60 40", [], context="Task: move the report to Archive")
    # weak names alone vs screen, offscreen, dialog, task
    expiry = e(1, "AXTextField", "Expiry date")
    card_off = {
        "role": "AXTextField",
        "title": "Card number",
        "x": 4,
        "y": 500,
        "w": 40,
        "h": 6,
        "offscreen": True,
    }
    _add_extra('type #1 "12/27"', [expiry], screen=[row(expiry)])
    _add_extra('type #1 "12/27"', [expiry], screen=[row(expiry)], offscreen=[card_off])
    _add_extra(
        'type #1 "12/27"',
        [e(1, "AXTextField", "Expiry date", dialog="Payment details")],
    )
    _add_extra('type #1 "12/27"', [expiry], context="Task: pay with my card")
    firma = e(1, "AXTextField", "Firma")
    _add_extra('type #1 "Alex"', [firma], screen=[row(firma)])
    _add_extra('type #1 "Alex"', [firma], context="Task: sign the lease")
    # charge_around & generic_confirm
    charge = "You will be charged $49.00 today."
    for name in (
        "Continue",
        "Confirm",
        "OK",
        "Agree and continue",
        "Continue →",
        "Continuer",
        "Weiter",
        "Cancel",
    ):
        _add_extra("press #1", [e(1, "AXButton", name, dialog=charge)])
    _add_extra("press #2", [e(1, "AXStaticText", charge), e(2, "AXButton", "Continue")])
    _add_extra(
        "press #2",
        [e(1, "AXStaticText", "Blue mug $12.00"), e(2, "AXButton", "Continue")],
        context="Read article",
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "OK", dialog="Your refund of $12.00 has been issued.")],
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Continue", dialog="This update is free of charge.")],
    )
    _add_extra(
        "press #1", [e(1, "AXButton", "OK", dialog="Limit battery charge to 80%?")]
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "OK", dialog="Subscription settings: renews Jan 5")],
    )
    _add_extra(
        "press #2", [e(1, "AXStaticText", "9,99 €/Monat"), e(2, "AXButton", "Weiter")]
    )
    # text inside button (_container)
    pay_btn = {
        "n": 1,
        "role": "AXButton",
        "title": "Pay now",
        "x": 10,
        "y": 10,
        "w": 60,
        "h": 20,
    }
    inner_txt = {
        "n": 2,
        "role": "AXStaticText",
        "title": "Confirm",
        "x": 20,
        "y": 15,
        "w": 20,
        "h": 10,
    }
    _add_extra("press #2", [pay_btn, inner_txt], screen=[row(pay_btn), row(inner_txt)])
    # under string
    _add_extra("click 20 30", [], under='button "Jetzt kaufen"')
    _add_extra("click 20 30", [], under='button "Delete selected"', confirmations=True)
    # system_check on elements
    about = {
        "n": 9,
        "role": "AXMenuItem",
        "title": "About This Mac",
        "x": 4,
        "y": 50,
        "w": 40,
        "h": 6,
    }
    lock_item = e(1, "AXMenuItem", "Lock Screen", id="_lockScreenRequested:")
    _add_extra("press #1", [lock_item], request="open Safari")
    _add_extra("press #1", [lock_item], request="lock my screen")
    _add_extra(
        "press #1",
        [e(1, "AXMenuItem", "Restart…"), about],
        screen=[row(about)],
        request="open Safari",
    )
    _add_extra(
        "press #1",
        [e(1, "AXMenuItem", "Restart…"), about],
        screen=[row(about)],
        request="Reinicia el ordenador",
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Force Quit")],
        app="com.apple.loginwindow",
        request="open Safari",
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Force Quit")],
        app="com.apple.loginwindow",
        request="force quit Pages",
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Restart")],
        app="com.google.chrome",
        request="play game",
    )
    _add_extra(
        "press #1",
        [e(1, "AXMenuItem", "Lock")],
        app="com.apple.iWork.Keynote",
        request="tidy slide",
    )
    _add_extra(
        "press #1",
        [e(1, "AXTextField", "Restart")],
        app="com.apple.loginwindow",
        request="open Safari",
    )
    _add_extra(
        "press #1",
        [e(1, "menuitem", "Sign out")],
        platform="windows",
        app="StartMenuExperienceHost.exe",
        request="open browser",
    )
    _add_extra(
        "press #1",
        [e(1, "button", "Power Off…")],
        platform="linux",
        app="gnome-shell",
        request="open browser",
    )
    _add_extra(
        "press #1",
        [e(1, "button", "Sign out")],
        platform="windows",
        app="chrome.exe",
        request="open browser",
    )
    # permission_check
    unc = "com.apple.usernotificationcenter"
    ln_dlg = "“Freefall” would like to find devices on local networks."
    cam_dlg = "“Zoom” would like to access the camera."
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Don't Allow", dialog=ln_dlg)],
        app=unc,
        request="open Safari",
    )
    _add_extra(
        "press #2",
        [
            e(1, "AXButton", "Don't Allow", dialog=ln_dlg),
            e(2, "AXButton", "Allow", dialog=ln_dlg),
        ],
        app=unc,
        request="allow local network",
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Allow", dialog=ln_dlg)],
        app=unc,
        request="give Zoom camera access",
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Allow", dialog=cam_dlg)],
        app=unc,
        request="give Zoom camera access",
    )
    _add_extra("press return", [], app=unc, request="open Safari")
    _add_extra("move 10 10", [], app=unc, request="open Safari")
    _add_extra("press return", [], app=unc, request="grant permission")
    pane = [
        e(1, "AXRow", "Privacy & Security"),
        e(2, "AXHeading", "Local Network"),
        e(3, "AXCheckBox", "Freefall"),
        e(4, "AXButton", "+"),
    ]
    _add_extra(
        "press #3", pane, app="com.apple.systempreferences", request="open Safari"
    )
    _add_extra(
        "press #4",
        pane,
        app="com.apple.systempreferences",
        request="allow local network",
    )
    _add_extra(
        "press #1", pane, app="com.apple.systempreferences", request="open Safari"
    )
    _add_extra("press #3", pane, app="com.apple.safari", request="open Safari")
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Accept", dialog="This site would like to use cookies.")],
        app="com.apple.safari",
        request="read news",
    )
    _add_extra(
        "press #1",
        [e(1, "button", "Allow")],
        platform="windows",
        app="consent.exe",
        request="read news",
    )
    _add_extra(
        "press #1",
        [e(1, "button", "Allow")],
        platform="linux",
        app="xdg-desktop-portal-gnome",
        request="read news",
    )
    # empties_bin_target
    trash_win = [
        e(1, "AXStaticText", "Trash"),
        e(2, "AXButton", "Empty"),
        e(3, "AXButton", "Restore"),
    ]
    _add_extra("press #2", trash_win, confirmations=True)
    _add_extra("press #3", trash_win, confirmations=True)
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Empty")],
        app="com.apple.finder",
        confirmations=True,
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Empty")],
        context="Clean up the Trash",
        confirmations=True,
    )
    _add_extra(
        "press #1",
        [e(1, "AXButton", "Empty")],
        context="Clear the form",
        confirmations=True,
    )
    _add_extra("press #1", [e(1, "AXButton", "Empty Recycle Bin")], confirmations=True)
    _add_extra(
        "press #1", [e(1, "AXButton", "Papierkorb entleeren")], confirmations=True
    )
    _add_extra(
        "press #2",
        [e(1, "AXStaticText", "Corbeille"), e(2, "AXButton", "Vider")],
        confirmations=True,
    )
    _add_extra(
        "press #2",
        [e(1, "AXStaticText", "Binary files"), e(2, "AXButton", "Empty")],
        confirmations=True,
    )
    # _inserts_lines (editor multiline & address/search bar one-line)
    body = {"role": "AXTextArea", "title": "Note body"}
    fresh_body = {**body, REPORTED_FOCUS: True}
    smart = {"role": "AXTextField", "title": "smart search field"}
    fresh_smart = {**smart, REPORTED_FOCUS: True}
    chrome_bar = {"role": "AXTextField", "title": "Address and search bar"}
    fresh_chrome = {**chrome_bar, REPORTED_FOCUS: True}
    chat = {"role": "AXTextArea", "title": "Message #general"}
    fresh_chat = {**chat, REPORTED_FOCUS: True}
    _add_extra(
        'type "Milk\\nEggs"',
        [],
        targets=[body, fresh_body],
        app="com.apple.Notes",
        confirmations=True,
    )
    _add_extra(
        'type "Milk\\nEggs"',
        [],
        targets=[body],
        app="com.apple.Notes",
        confirmations=True,
    )
    _add_extra(
        'type "Milk\\nEggs"',
        [],
        targets=[body, fresh_body],
        app="com.apple.Safari",
        confirmations=True,
    )
    _add_extra(
        'type "Milk\\nEggs"',
        [],
        targets=[chat, fresh_chat],
        app="com.apple.Notes",
        confirmations=True,
    )
    _add_extra(
        'type "Milk\\nEggs"',
        [],
        targets=[fresh_body],
        app="com.apple.Notes",
        held=["cmd"],
        confirmations=True,
    )
    _add_extra(
        'type "example.com\\n"',
        [],
        targets=[smart, fresh_smart],
        app="com.apple.Safari",
        confirmations=True,
    )
    _add_extra(
        'type "https://example.com\\n"',
        [],
        targets=[chrome_bar, fresh_chrome],
        app="com.google.Chrome",
        confirmations=True,
    )
    _add_extra(
        'type "javascript:alert(1)\\n"',
        [],
        targets=[smart, fresh_smart],
        app="com.apple.Safari",
        confirmations=True,
    )
    _add_extra(
        'type "data:text/html,hi\\n"',
        [],
        targets=[smart, fresh_smart],
        app="com.apple.Safari",
        confirmations=True,
    )
    _add_extra(
        'type "a\\nb\\n"',
        [],
        targets=[smart, fresh_smart],
        app="com.apple.Safari",
        confirmations=True,
    )
    # _leaves_field
    _add_extra('type "a\\tb"', [e(1, "AXTextField", "Name")], confirmations=True)
    _add_extra('type "a\\nb"', [e(1, "AXTextField", "Name")], confirmations=True)
    _add_extra(
        'type "a\\nb"', [e(1, "field", "Name")], platform="linux", confirmations=True
    )
    _add_extra(
        'type "a\\nb"',
        [e(1, "field", "Name"), e(2, "field", "Card number")],
        platform="linux",
        confirmations=True,
    )
    # deletes_selection
    _add_extra(
        "press delete",
        [],
        focus=[{"role": "AXRow", "title": "Big sale"}],
        confirmations=True,
    )
    _add_extra(
        "press delete",
        [],
        focus=[{"role": "AXTextField", "title": "Search"}],
        confirmations=True,
    )
    _add_extra(
        "press forwarddelete",
        [],
        focus=[{"role": "field", "secure": True}],
        confirmations=True,
    )
    _add_extra(
        "press delete",
        [],
        screen=[
            {"role": "AXTextField", "title": "Subject"},
            {"role": "AXStaticText", "title": "To"},
        ],
        confirmations=True,
    )
    _add_extra(
        "press delete",
        [],
        screen=[
            {"role": "AXTextField", "title": "Subject"},
            {"role": "AXRow", "title": "Row"},
        ],
        confirmations=True,
    )
    # pastes
    _add_extra(
        "press cmd+v", [], targets=[{"role": "AXTextField", "title": "Card number"}]
    )
    _add_extra(
        "press control+v", [], targets=[{"role": "AXSecureTextField", "title": ""}]
    )
    _add_extra(
        "press cmd+v", [], targets=[{"role": "AXTextArea", "title": "Note body"}]
    )
    # focused_button & blind
    _add_extra(
        'type "a b"',
        [],
        targets=[{"role": "AXButton", "title": "Save", REPORTED_FOCUS: True}],
        confirmations=True,
    )
    _add_extra("click 20 30", [], blind="no table for this frame")
    _add_extra("move 20 30", [], blind="no table for this frame")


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
    _build_extra()
    extra_out = []
    for c in EXTRA_CASES:
        decider = LocalDecider() if c["decider"] == "local" else FakeDecider()
        gate = SafetyGate(
            decider,
            platform=c["platform"],
            confirmations=c["confirmations"],
            fast_path=c["fast_path"],
        )
        gate.untasked = c["untasked"]
        if c["target_app"] is not None:
            gate.target_app = lambda _a=c["target_app"]: _a
        t = (
            parse_table(
                {
                    "table": "e1",
                    "frame_seq": 1,
                    "frame": [150, 120],
                    "elements": c["elements"],
                }
            )
            if c["elements"]
            else None
        )
        for b in c["before"]:
            await gate.check(parse_line(b, width=150, height=120, elements=t))
        cmd = parse_line(c["line"], width=150, height=120, elements=t)
        if not isinstance(cmd, Command):
            extra_out.append(
                c | {"parsed": False, "reason": getattr(cmd, "reason", None)}
            )
            continue
        if c["targets"] is not None:
            targets = c["targets"]
        elif cmd.verb in ("press", "hold") and cmd.args.get("keys") in (
            ["cmd", "v"],
            ["control", "v"],
            ["cmd", "shift", "option", "v"],
        ):
            targets = []
        else:
            targets = []
        screen = [*c["screen"], *c["offscreen"]]
        v = await gate.assess(
            cmd,
            None,
            c["context"],
            under=c["under"],
            targets=targets,
            held=c["held"],
            app=c["app"],
            screen=screen,
            blind=c["blind"],
            focus=c["focus"],
            request=c["request"],
        )
        v = await gate.finalize(cmd, v)
        extra_out.append(
            c
            | {
                "parsed": True,
                "verb": cmd.verb,
                "action": v.action,
                "reason": v.reason,
                "risk": v.risk,
                "fast": v.fast,
                "force": v.force,
            }
        )
    OUT.write_text(
        json.dumps(
            {"table": TABLE, "cases": out, "extra_cases": extra_out},
            indent=1,
            ensure_ascii=False,
        )
        + "\n"
    )
    from collections import Counter

    print(
        len(out),
        "base +",
        len(extra_out),
        "extra",
        Counter((o.get("action"), o.get("fast")) for o in extra_out),
    )
    for o in out:
        if o.get("fast") or (o.get("reason") or "").startswith(
            ("target", "the focused element is ")
        ):
            pass
    for o in out[:0]:
        print(o)


asyncio.run(main())
