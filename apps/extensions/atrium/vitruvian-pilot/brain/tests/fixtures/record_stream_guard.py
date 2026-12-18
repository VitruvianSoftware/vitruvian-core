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

"""Records the pinned Python Freefall stream guard (brain/stream_guard.py).

Each case is a list of chunks fed to one StreamGuard: a plain string, or a
Delta (text, offset, attempt). For every chunk: the text the guard passed
on, and its state after as one row: [text passed on, attempt, repeats,
reordered, restarts, why it stopped trusting the stream, chunks waiting for
a gap]; and the guard's text at the end. The cases are
written by hand for each rule, and cut by Freefall's own `unreliable()`
(repeated, reordered and late chunks, a reply started over) over several
replies, chunk sizes and seeds.

    /tmp/ff/bin/python -I record_stream_guard.py stream_guard.json
"""

import json
import sys
from pathlib import Path

from freefall.brain.stream_guard import MAX_PENDING, StreamGuard
from freefall.providers.base import Delta
from freefall.providers.fake import DEMO_SCRIPT, unreliable


def chunk(c):
    if isinstance(c, Delta):
        return {"text": str(c), "offset": c.offset, "attempt": c.attempt}
    return c


def run(chunks):
    g = StreamGuard()
    steps = []
    for c in chunks:
        out = g.feed(c)
        # [out, attempt, repeats, reordered, restarts, diverged, missing]
        steps.append(
            [out, g.attempt, g.repeats, g.reordered, g.restarts, g.diverged, g.missing]
        )
    return {"chunks": [chunk(c) for c in chunks], "steps": steps, "text": g.text}


def D(text, offset, attempt=0):
    return Delta(text, offset, attempt)


REPLY = 'click 10 20\ntype "héllo wörld 🙂"\nkey cmd+return\ndone "sent"\n'
REPLIES = [
    REPLY,
    DEMO_SCRIPT,
    "scroll down\nscroll down\nscroll down\n",
    'say "日本語のテキスト"\nwait 300\n',
    "a",
    "",
]

HAND = {
    "plain strings pass through, repeats included": ["scroll down\n", "scroll down\n"],
    "in order": [D("click", 0), D(" 10 20\n", 5)],
    "a chunk delivered twice": [D("click", 0), D("click", 0), D(" 10\n", 5)],
    "a chunk inside what arrived": [D("click 10\n", 0), D("ick", 2)],
    "ahead of a gap waits": [D(" 10\n", 5), D("click", 0)],
    "two waiting, filled in reverse": [D("20\n", 9), D(" 10 ", 5), D("click", 0)],
    "a waiting chunk delivered twice": [D(" 10\n", 5), D(" 10\n", 5), D("click", 0)],
    "a waiting chunk with other text": [D(" 10\n", 5), D(" 99\n", 5)],
    "overlapping chunks that agree": [D("click 1", 0), D("k 10\n", 3)],
    "overlapping chunks that disagree": [D("click 1", 0), D("k 99\n", 3)],
    "a repeat with other text": [D("click 10\n", 0), D("clack", 0)],
    "a negative offset": [D("x", -1)],
    "a late chunk from an older attempt": [D("click", 0, 1), D("click", 0, 0)],
    "a restart that agrees": [
        D("click 10\n", 0),
        D("click 10\n", 0, 1),
        D("done\n", 9, 1),
    ],
    "a restart shorter than what ran": [
        D("click 10\nwait 5\n", 0),
        D("click", 0, 1),
        D(" 10\nwait 5\ndone\n", 5, 1),
    ],
    "a restart that disagrees": [D("click 10\n", 0), D("click 99\n", 0, 1)],
    "a short restart that disagrees": [D("click 10\n", 0), D("cl0", 0, 1)],
    "a restart's chunk ahead of its gap": [
        D("click 10\n", 0),
        D(" 10\n", 5, 1),
        D("click", 0, 1),
    ],
    "nothing after diverging": [
        D("click 10\n", 0),
        D("click 99\n", 0, 1),
        D("done\n", 9, 1),
        "plain\n",
    ],
    "a restart skips two attempts": [D("click 10\n", 0), D("click 10\ndone\n", 0, 3)],
    "a restart clears what was waiting": [
        D("click", 0),
        D("20\n", 9),
        D("click 10\n", 0, 1),
        D("x", 9, 0),
    ],
    "a gap never filled": [D("click", 0), D(" 20\n", 8)],
    "code points, not bytes": [D("héllo ", 0), D("🙂\n", 6), D("wörld", 7)],
    "an astral repeat": [D("🙂🙂\n", 0), D("🙂", 1)],
    "empty chunks": [D("", 0), "", D("", 3), D("a\n", 0)],
    "an empty chunk past the end": [D("ab", 0), D("", 5)],
    "a plain string after deltas": [D("click", 0), " 10\n"],
    "a delta after plain strings": ["click", D(" 10\n", 5)],
    "a delta that disagrees with plain text": ["click", D("X", 0)],
    "too many out of order": [D("x", 2 * i + 2) for i in range(MAX_PENDING)]
    + [D("y", 1000)],
    "exactly enough out of order": [D("x", i + 1) for i in range(MAX_PENDING)]
    + [D("y", 0)],
    "a pending chunk overtaken": [D("ck 1", 2), D("click 10\n", 0)],
    "a pending chunk overtaken with other text": [D("cX 1", 2), D("click 10\n", 0)],
    "a pending chunk partly overtaken": [D("ck 10 20\n", 2), D("clic", 0)],
    "a pending chunk partly overtaken with other text": [
        D("cX 10 20\n", 2),
        D("clic", 0),
    ],
}


def main():
    cases = [{"name": k, **run(v)} for k, v in HAND.items()]
    for r, reply in enumerate(REPLIES):
        for size in (2, 7, 16):
            for seed in range(4):
                for restart in (None, 2, 5):
                    pieces = unreliable(reply, size, seed, restart)
                    cases.append(
                        {
                            "name": f"unreliable reply {r} chunk {size} seed {seed} restart {restart}",
                            **run(pieces),
                        }
                    )
    lines = ",\n".join(json.dumps(c, ensure_ascii=False) for c in cases)
    Path(sys.argv[1]).write_text(f"[\n{lines}\n]\n", encoding="utf-8")
    print(f"{len(cases)} cases, {sum(len(c['steps']) for c in cases)} chunks")


main()
