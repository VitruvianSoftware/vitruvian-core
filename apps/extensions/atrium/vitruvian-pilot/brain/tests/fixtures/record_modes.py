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

"""Records the pinned Python Freefall rules for what each mode lets a line do:

- shortcuts: for `press` lines on macOS, Windows and Linux, whether Background
  refuses them (`global_shortcut`) and whether Private Drive does
  (`private_drive_shortcut`);
- typing: `type_too_long` for type lines around the Windows Drive limit, in
  each mode and platform;
- recovery: `recoverable` for each client refusal in each mode.

    /tmp/ff/bin/python -I record_modes.py modes.json
"""

import json
import sys
from pathlib import Path

from freefall.brain.loop import global_shortcut, private_drive_shortcut
from freefall.commands import Command, parse_line
from freefall.server.dispatch import RECOVERY_HINTS, recoverable, type_too_long

MODS = [
    "",
    "cmd+",
    "ctrl+",
    "alt+",
    "shift+",
    "cmd+shift+",
    "cmd+alt+",
    "ctrl+cmd+",
    "cmd+alt+shift+",
    "ctrl+shift+",
    "alt+shift+",
    "rightcmd+",
    "fn+cmd+",
    "globe+",
    "win+",
    "super+",
    "option+",
    "ctrl+alt+",
    "cmd+shift+ctrl+",
]
KEYS = [
    "space",
    "tab",
    "q",
    "escape",
    "d",
    "f5",
    "f2",
    "f3",
    "f8",
    "3",
    "4",
    "5",
    "s",
    "r",
    "c",
    "v",
    "return",
    "w",
    "a",
    "left",
]
LONE = [
    "press cmd",
    "press win",
    "press super",
    "press ctrl+escape",
    "press alt+f2",
    "press rightalt+tab",
    "press rightshift+cmd+tab",
    "press fn+ctrl+f2",
    "press globe+cmd+space",
]


def cmd(text):
    c = parse_line(text, width=100, height=100)
    return c if isinstance(c, Command) else None


def main():
    shortcuts = []
    for line in [f"press {m}{k}" for m in MODS for k in KEYS] + LONE:
        c = cmd(line)
        if c is None:
            continue
        for platform in ("macos", "windows", "linux"):
            shortcuts.append(
                {
                    "line": line,
                    "platform": platform,
                    "global": global_shortcut(c, platform),
                    "private_drive": private_drive_shortcut(c, platform),
                }
            )
    typing = []
    texts = ["a" * n for n in (0, 1, 999, 1000, 1001, 1500, 4000)] + [
        "\u00e9" * 1000,
        "\u00e9" * 999 + "ab",
        "\u00e9" * 600 + "a" * 401,
        "\U0001f642" * 400 + "a" * 600,
        "\U0001f642" * 400 + "a" * 601,
        "\u00e9" * 1001,
    ]
    for text in texts:
        c = cmd(f"type {json.dumps(text, ensure_ascii=False)}")
        if c is None:
            continue  # the parser refuses it (empty, or over its own limit)
        for mode in ("dry-run", "background", "drive", "guide"):
            for platform in ("macos", "windows", "linux"):
                typing.append(
                    {
                        "text": text,
                        "mode": mode,
                        "platform": platform,
                        "refusal": type_too_long(c, mode, platform),
                    }
                )
    for line in ["click 10 10", "press return"]:
        typing.append(
            {
                "line": line,
                "mode": "drive",
                "platform": "windows",
                "refusal": type_too_long(cmd(line), "drive", "windows"),
            }
        )
    recovery = []
    errors = (
        list(RECOVERY_HINTS)
        + [f"{e}: some detail" for e in RECOVERY_HINTS]
        + ["stale_target", "denied", "", "open_not_found:x"]
    )
    for error in errors:
        for mode in ("dry-run", "background", "drive", "guide"):
            recovery.append(
                {
                    "error": error,
                    "mode": mode,
                    "recoverable": recoverable(error, mode) is not None,
                }
            )
    out = {"shortcuts": shortcuts, "typing": typing, "recovery": recovery}
    Path(sys.argv[1]).write_text(
        json.dumps(out, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    print(
        len(shortcuts),
        "shortcut cases,",
        sum(s["global"] for s in shortcuts),
        "global,",
        sum(s["private_drive"] for s in shortcuts),
        "private drive;",
        len(typing),
        "typing,",
        sum(t["refusal"] is not None for t in typing),
        "refused;",
        len(recovery),
        "recovery",
    )


main()
