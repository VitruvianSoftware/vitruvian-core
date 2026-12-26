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

"""Records Freefall's `typed_text.py` and `brain/loop.py`'s `typed_kind`.

    /private/tmp/claude-501/s/266241787212/scratchpad/oracle1226/bin/python -I record_typed_text.py typed_text.json
"""

import json
import sys
from pathlib import Path

from freefall import typed_text
from freefall.brain.loop import typed_kind

PASSWORD = "Tr0ub4dor&3-horse"
CARD = "4111 1111 1111 1111"
CARD_BAD = "4111 1111 1111 1112"
PLAIN = "lunch with Priya at noon"


def main():
    kind_of_cases = [
        (CARD, "text"),
        (CARD.replace(" ", ""), "text"),
        ("4111-1111-1111-1111", "password"),
        (CARD_BAD, "text"),
        (CARD_BAD, "payment"),
        ("123456789012", "text"),  # 12 digits (too short)
        ("41111111111111111111", "text"),  # 20 digits (too long)
        ("secret", "password"),
        ("secret", "credential"),
        ("secret", "payment"),
        ("secret", "unknown-kind"),
        ("secret", "text"),
    ]
    kind_of = [
        {"value": v, "hint": h, "out": typed_text.kind_of(v, h)}
        for v, h in kind_of_cases
    ]

    typed_kind_cases = [
        "always asks: credentials: the focused field is a password field, or could not be read",
        'always asks: credentials: field "Username"',
        'always asks: payment: field "CVV"',
        "",
        None,
        "other reason",
    ]
    typed_kinds = [
        {"reason": r, "out": typed_kind(r)} for r in typed_kind_cases
    ]

    placeholder_cases = [
        ("", "text"),
        ("a", "text"),
        ("ab", "text"),
        ("hunter2", None),
        (CARD, None),
        ("secret", "password"),
    ]
    placeholders = [
        {"value": v, "kind": k, "out": typed_text.placeholder(v, k)}
        for v, k in placeholder_cases
    ]

    # Stateless scrub cases (before remembering anything).
    typed_text.forget_all()
    stateless_inputs = [
        'type "hunter2"',
        'type #3 "hunter2" (ok)',
        "write: \u201csmart quotes\u201d",
        'cmd 1.2  type "unterminated',
        f'type "{CARD}"',
        'rejected: \'type "abc"\' (too long)',
        "press cmd+t",
        "",
        "type [typed 7 chars: text]",
        '{"type": "object"}',
        "type hunter2x",
        "type: hunter2x",
        "type #3 hunter2x",
        "confirm: type hunter2x",
        "cmd 1.2  type ok",
        "- write hi",
        "Type the query into the box",
        "the type of field is unknown",
        "TYPE 'CaseInsensitive'",
        "type `backticks`",
        "type \u2018single smart\u2019",
    ]
    stateless_scrub = [
        {"text": s, "out": typed_text.scrub(s)} for s in stateless_inputs
    ]

    # Stateful scrub with remembered values, precedence, word boundaries.
    typed_text.forget_all()
    remembered = [
        (PASSWORD, "password"),
        (PASSWORD, "text"),  # weaker must not overwrite stronger
        ("done", "text"),
        ("ok", "text"),
        ("alpha", "credential"),
        ("alpha beta", "payment"),
        (CARD, "text"),
        ("plain", "text"),
        ("plain", "credential"),  # stronger overwrites weaker
    ]
    for v, k in remembered:
        typed_text.remember(v, k)
    stateful_inputs = [
        f"done: signed in with {PASSWORD}, then {PASSWORD}!",
        PASSWORD,
        "undone, done.",
        "ok then",
        'type "ok"',
        "alpha beta and alpha",
        f"paid with {CARD}",
        "plain and plaintext",
    ]
    stateful_scrub = [
        {"text": s, "out": typed_text.scrub(s)} for s in stateful_inputs
    ]

    # scrub_obj with and without keep.
    obj_input = {
        "a": [PASSWORD, 3, True, None, ["x", PASSWORD, f'type "{PLAIN}"']],
        "title": f"email: {PASSWORD}",
        "nested": {"title": f"keep? no {PASSWORD}", "note": f"note {PASSWORD}"},
    }
    scrub_objs = [
        {"obj": obj_input, "keep": [], "out": typed_text.scrub_obj(obj_input)},
        {
            "obj": obj_input,
            "keep": ["title"],
            "out": typed_text.scrub_obj(obj_input, frozenset({"title"})),
        },
    ]

    # Eviction: exceeding MAX_VALUES drops oldest.
    typed_text.forget_all()
    for i in range(typed_text.MAX_VALUES + 5):
        typed_text.remember(f"secret_val_{i:04d}", "text")
    eviction = {
        "oldest_dropped": typed_text.scrub("secret_val_0000"),
        "kept_boundary": typed_text.scrub("secret_val_0005"),
        "newest_kept": typed_text.scrub(f"secret_val_{typed_text.MAX_VALUES + 4:04d}"),
    }

    typed_text.forget_all()
    out = {
        "consts": {
            "max_values": typed_text.MAX_VALUES,
            "min_value_chars": typed_text.MIN_VALUE_CHARS,
            "word_only_below": typed_text.WORD_ONLY_BELOW,
            "kinds": list(typed_text.KINDS),
        },
        "kind_of": kind_of,
        "typed_kind": typed_kinds,
        "placeholder": placeholders,
        "stateless_scrub": stateless_scrub,
        "remembered": [{"value": v, "kind": k} for v, k in remembered],
        "stateful_scrub": stateful_scrub,
        "scrub_obj": scrub_objs,
        "eviction": eviction,
    }
    Path(sys.argv[1]).write_text(
        json.dumps(out, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    print(
        len(kind_of),
        "kind_of,",
        len(typed_kinds),
        "typed_kind,",
        len(stateless_scrub),
        "stateless,",
        len(stateful_scrub),
        "stateful,",
        len(scrub_objs),
        "scrub_obj",
    )


if __name__ == "__main__":
    main()
