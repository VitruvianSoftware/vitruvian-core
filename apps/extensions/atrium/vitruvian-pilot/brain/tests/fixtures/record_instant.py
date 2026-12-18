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

"""Records the pinned Python Freefall instant commands (freefall/instant.py).

- match: `instant.match(text, last_scroll=, now=, platform=, app=)` on many
  phrases, each in several contexts (platforms, the app input goes to, a
  recent scroll or none), and the intent it returns (or None);
- plan: `instant.plan(intent, width, height, pointer)` for every intent
  matched, on a few frames and pointers: the lines, or the InstantError;
- link: `open_links.instant_link(name)`;
- browser: `instant.is_browser(app)`;
- pointer: `instant.pointer_in_frame(gx, gy, frame, displays)`.

    /tmp/ff/bin/python -I record_instant.py instant.json
"""

import dataclasses
import json
import sys
from types import SimpleNamespace

from freefall import instant
from freefall.open_links import instant_link

OUT = sys.argv[1]

VERBS = [
    "scroll down",
    "scroll up",
    "Scroll Down",
    "SCROLL UP",
    "scroll down 5",
    "scroll up by 12",
    "scroll down 30",
    "scroll down 31",
    "scroll down 0",
    "scroll down 7 times",
    "scroll up 2 notches",
    "scroll down 3 lines",
    "scroll down a bit",
    "scroll down a little bit",
    "scroll up a little",
    "scroll down a lot",
    "scroll down more",
    "scroll sideways",
    "scroll down 1000",
    "scroll down a page",
    "scroll up a full page",
    "scroll down one page",
    "scroll down two pages",
    "scroll down 3 screens",
    "go down a page",
    "move up half a page",
    "scroll down half of a page",
    "scroll down 10 pages",
    "scroll down 11 pages",
    "scroll down by a whole page",
    "scroll up five entire screens",
    "page down",
    "page up",
    "Page Down",
    "another page",
    "one more page",
    "next page",
    "another screen",
    "another",
    "another one",
    "next full page",
    "next tab",
    "previous tab",
    "prev tab",
    "go to the next tab",
    "switch to previous tab",
    "the next tab",
    "zoom in",
    "zoom out",
    "Zoom In",
    "find",
    "find on this page",
    "find in the page",
    "open the find bar",
    "show find",
    "search this page",
    "search on the page",
    "abre la barra de búsqueda",
    "buscar en esta página",
    "buscar en esta pagina",
    "back",
    "go back",
    "go back a page",
    "atrás",
    "atras",
    "ir atrás",
    "vuelve atrás",
    "volver",
    "regresar",
    "go forward",
    "forward",
    "adelante",
    "ir adelante",
    "avanzar",
    "reload",
    "refresh",
    "reload the page",
    "refresh this page",
    "recarga",
    "actualizar la página",
    "new tab",
    "open a new tab",
    "open new tab",
    "a new tab",
    "nueva pestaña",
    "abre una nueva pestana",
    "undo",
    "undo that",
    "undo it",
    "deshacer",
    "deshace eso",
    "¿deshacer",
    "¡atrás",
    "atra\u0301s",
    "deshacer?",
    "press cmd+t",
    "press command shift t",
    "press the return key",
    "press escape",
    "press ctrl+alt+delete",
    "press f5",
    "press cmd++",
    "press cmd shift option control t x",
    "press foo",
    "press",
    "press cmd+",
    "press\tcmd+t",
    "press\u00a0enter",
    "Press Enter",
    "press the space keys",
    "press +",
    "click",
    "click here",
    "click there",
    "click it",
    "double click",
    "double-click",
    "right click",
    "right-click that",
    "triple click",
    "click the button",
    "type hello",
    'type "hello world"',
    "type 'quoted'",
    "type “curly”",
    "type a reply to Anna",
    "type hello and goodbye",
    "type the answer",
    "type",
    'type ""',
    "type hello, world",
    "type " + "x" * 2000,
    "type " + "x" * 2001,
    'type "tab\there"',
    "open Safari",
    "open the Notes app",
    "open my Downloads folder",
    "open Visual Studio Code",
    "open System Settings application",
    "open a new tab",
    "open tab",
    "open it",
    "open the settings and turn on dark mode",
    "open " + "x" * 60,
    "open " + "x" * 61,
    "open one two three four",
    "open one two three four five",
    "open Notes.",
    "open Safari.app",
    "open budget.csv",
    "open amazon.com",
    "open Amazon.com.",
    "open www.example.org/path",
    "open example.org:8443",
    "open example.org:8443.",
    "open https://example.com",
    "open http://x.y/a?b#c",
    "open mailto:anna@example.com",
    "open ftp://files.example.com",
    "open javascript:alert(1)",
    "open 'amazon.com'",
    'open "my file.txt"',
    "open com.apple.Notes",
    "open example.invalidtld",
    "open news.google.com.",
    "open Example.COM",
    "open http:example.com.",
    "open https:example.com.",
    "open mailto:anna@example.com.",
    "open localhost:3000",
    "open 192.168.1.1",
    "open sub.domain.co.uk/page.",
    "open e.g.",
    "open ~/Documents",
    "open /Applications/Safari.app",
    "again",
    "once more",
    "one more time",
    "keep going",
    "keep scrolling",
    "scroll more",
    "more",
    "a little more",
    "little more",
    "a tiny bit more",
    "a wee bit more",
    "bit more",
    "please scroll down",
    "scroll down please",
    "Hey Freefall, scroll down",
    "freefall scroll down",
    "can you scroll down please.",
    "could you please go back",
    "scroll down, please",
    "scroll down!",
    "scroll down.",
    "scroll down...",
    "  scroll down  ",
    "scroll down\nand up",
    "",
    "   ",
    ".",
    "scroll  down",
    "scroll\tdown",
    "Scroll down’",
    "please",
    "hey freefall,",
    "go to the inbox",
    "summarize this page",
    "what's on screen?",
    "click the blue button and then save",
]
CONTEXTS = [
    {"platform": "macos", "app": None, "last_scroll": None},
    {"platform": "macos", "app": "Safari", "last_scroll": [100.0, 0, 360]},
    {"platform": "windows", "app": "chrome.exe", "last_scroll": [100.0, 0, -240]},
    {
        "platform": "linux",
        "app": "Firefox Developer Edition",
        "last_scroll": [80.0, 0, 360],
    },
    {"platform": None, "app": "Notes", "last_scroll": [100.0, 0, 0]},
    # Small scrolls: half of them is under one 40 px line.
    {"platform": "macos", "app": "Safari", "last_scroll": [100.0, 30, -50]},
]
NOW = 110.0

BROWSERS = [
    None,
    3,
    "",
    "Safari",
    "safari",
    " Google Chrome ",
    "Google Chrome Canary",
    "chrome.exe",
    "CHROME.EXE",
    "msedge",
    "Microsoft Edge Beta",
    "Arc",
    "Zen Browser",
    "Brave",
    "Brave Browser",
    "Opera GX",
    "operator",
    "Firefox",
    "Mozilla Firefox",
    "firefoxy",
    "Safari Technology Preview",
    "Notes",
    "Xcode",
    "chromium",
    "Chromium.exe",
    "naver whale",
    "gnome web",
    "Vivaldi",
    "comet",
    "dia",
    "Terminal",
]
LINKS = [
    "amazon.com",
    "Amazon.com",
    "amazon.com.",
    "www.amazon.com/deals?x=1#top",
    "example.org:8443",
    "example.org:84a3",
    "example.org:",
    "notes",
    "Notes.app",
    "budget.csv",
    "report.pdf",
    "com.apple.Notes",
    "org.mozilla.firefox",
    "io.github.app",
    "net.x",
    "https://example.com",
    "http:",
    "mailto:a@b.c",
    "javascript:alert(1)",
    "x.invalidtld",
    "x.co",
    "a.b.c.d.museum",
    "-bad.com",
    "bad-.com",
    "a..com",
    "xn--p1ai",
    "пример.рф",
    "exa_mple.com",
    "e.g",
    "ex.ample.c",
    "x" * 64 + ".com",
    "x" * 63 + ".com",
    "localhost",
    "192.168.0.1",
    "1.2.3.4.com",
    "example.com/a b",
    "C:\\\\path",
    "file:///etc/passwd",
]
POINTERS = [
    (10.0, 10.0),
    (0.0, 0.0),
    (1511.9, 981.9),
    (1512.0, 100.0),
    (-1.0, 5.0),
    (700.5, 400.25),
    (float("nan"), 3.0),
    (float("inf"), 3.0),
    ("1", 2),
    (2000.0, 500.0),
    (1600.0, 200.0),
]
DISPLAYS = {
    1: {"id": 1, "width_pt": 1512, "height_pt": 982, "scale": 2, "origin": [0, 0]},
    2: {"id": 2, "width_pt": 1920, "height_pt": 1080, "scale": 1, "origin": [1512, 0]},
    3: {"id": 3, "width_pt": 0, "height_pt": 100, "scale": 1, "origin": [0, 0]},
}
FRAMES = [
    {"width": 1280, "height": 832, "meta": {"display": 1}},
    {"width": 1920, "height": 1080, "meta": {"display": 2}},
    {
        "width": 640,
        "height": 400,
        "meta": {"display": 1, "region": [100, 100, 640, 400]},
    },
    {"width": 640, "height": 400, "meta": {"display": 9}},
    {"width": 640, "height": 400, "meta": {"display": 3}},
    {"width": 640, "height": 400, "meta": {"region": [100, 100, 0, 400]}},
    {"width": 640, "height": 400, "meta": {"region": [100, 100, "640", 400]}},
]
PLAN_FRAMES = [
    (128, 96, None),
    (128, 96, (10, 20)),
    (1280, 832, (1279, 831)),
    (1280, 832, (1280, 5)),
    (0, 96, None),
]


def wire(v):
    """A pointer coordinate as JSON: NaN and infinity as {"float": "nan"|"inf"}."""
    if isinstance(v, float) and (v != v or v in (float("inf"), float("-inf"))):
        return {"float": repr(v)}
    return v


def intent_json(i):
    return None if i is None else dataclasses.asdict(i)


def plan_case(intent, w, h, p):
    try:
        return {"lines": instant.plan(intent, w, h, p)}
    except instant.InstantError as e:
        return {"error": str(e)}


def main():
    out = {"match": [], "plan": [], "link": [], "browser": [], "pointer": []}
    seen = set()
    for text in VERBS:
        for ctx in CONTEXTS:
            ls = tuple(ctx["last_scroll"]) if ctx["last_scroll"] else None
            i = instant.match(
                text, last_scroll=ls, now=NOW, platform=ctx["platform"], app=ctx["app"]
            )
            out["match"].append(
                {"text": text, **ctx, "now": NOW, "intent": intent_json(i)}
            )
            if i is not None and i not in seen:
                seen.add(i)
                for w, h, p in PLAN_FRAMES:
                    out["plan"].append(
                        {
                            "intent": intent_json(i),
                            "width": w,
                            "height": h,
                            "pointer": p,
                            **plan_case(i, w, h, p),
                        }
                    )
    # A recent scroll only counts within 15 s, and not when it moved nothing.
    for t, now in [(100.0, 115.0), (100.0, 115.1), (100.0, 99.0), (100.0, None)]:
        for text in ("again", "a little more", "another page"):
            ls = (t, 0, 360)
            i = instant.match(text, last_scroll=ls, now=now, platform="macos", app=None)
            out["match"].append(
                {
                    "text": text,
                    "platform": "macos",
                    "app": None,
                    "last_scroll": list(ls),
                    "now": now,
                    "intent": intent_json(i),
                }
            )
    for name in LINKS:
        out["link"].append({"name": name, "link": instant_link(name)})
    for app in BROWSERS:
        out["browser"].append({"app": app, "browser": instant.is_browser(app)})
    for f in FRAMES:
        frame = SimpleNamespace(width=f["width"], height=f["height"], meta=f["meta"])
        for gx, gy in POINTERS:
            p = instant.pointer_in_frame(gx, gy, frame, DISPLAYS)
            out["pointer"].append(
                {
                    "frame": f,
                    "x": wire(gx),
                    "y": wire(gy),
                    "point": list(p) if p else None,
                }
            )
    out["displays"] = {str(k): v for k, v in DISPLAYS.items()}
    with open(OUT, "w") as fh:
        json.dump(out, fh, indent=1, ensure_ascii=False)
        fh.write("\n")
    print({k: len(v) for k, v in out.items()})


main()
