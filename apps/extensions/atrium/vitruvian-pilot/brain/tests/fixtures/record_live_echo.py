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

"""Records the pinned Python Freefall Live echo and utterance rules:

- playback: scripted PlaybackMatch sequences (append, filter, clear) taken from
  upstream's tests/test_openai_live_voice.py and edge cases;
- transcript: scripted TranscriptEcho sequences (note, is_echo, clear) covering
  windowing, stemming, person swaps, coverage, answer prefixes, stop immunity,
  CJK tokenization, keep limit, and noise tags;
- utterance: clean_transcript and is_stop cases covering fullwidth brackets,
  dictated parentheticals, and noise annotations.

    oracle1226/bin/python -I record_live_echo.py live_echo.json
"""

import base64
import hashlib
import json
import math
import struct
import sys
from pathlib import Path

from freefall.audio.utterance import clean_transcript, is_stop
from freefall.live.echo import PlaybackMatch, TranscriptEcho


def pcm_bytes(samples):
    return struct.pack(f"<{len(samples)}h", *samples)


def b64(data):
    return base64.b64encode(data).decode("ascii")


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def run_playback_case(name, steps):
    match = PlaybackMatch()
    recorded = []
    for step in steps:
        op = step["op"]
        if op == "append":
            raw = base64.b64decode(step["pcm"])
            match.append(raw, step["now"])
            recorded.append({"op": "append", "pcm": step["pcm"], "now": step["now"]})
        elif op == "clear":
            match.clear()
            recorded.append({"op": "clear"})
        elif op == "filter":
            raw = base64.b64decode(step["pcm"])
            out = match.filter(raw, step["now"])
            recorded.append(
                {
                    "op": "filter",
                    "pcm": step["pcm"],
                    "now": step["now"],
                    "zeroed": out == bytes(len(raw)),
                    "sha256": sha256(out),
                }
            )
    return {"name": name, "steps": recorded}


def playback_cases():
    cases = []
    wave = [
        int(12000 * math.sin(i * 0.06 + i * i * 0.000018) + 3600 * math.sin(i * 0.19))
        for i in range(4800)
    ]
    echo = [x // 5 + i % 23 for i, x in enumerate(wave[1967:2927])]
    user_mixed = [
        int(9500 * math.sin(i * 0.087)) + x // 5 for i, x in enumerate(wave[1967:2927])
    ]
    cases.append(
        run_playback_case(
            "spoken_reply_does_not_interrupt_itself",
            [
                {"op": "append", "pcm": b64(pcm_bytes(wave[:2400])), "now": 10.0},
                {"op": "append", "pcm": b64(pcm_bytes(wave[2400:])), "now": 10.0},
                {"op": "filter", "pcm": b64(pcm_bytes(echo)), "now": 10.21},
                {"op": "append", "pcm": b64(pcm_bytes(wave[:960])), "now": 10.21},
                {"op": "filter", "pcm": b64(pcm_bytes(user_mixed)), "now": 10.21},
                {"op": "clear"},
                {"op": "filter", "pcm": b64(pcm_bytes(echo)), "now": 10.21},
            ],
        )
    )

    for below_db in (6, 8, 10):
        voice = [math.sin(i * 0.087) for i in range(len(echo))]
        echo_power = sum(x * x for x in echo) / len(echo)
        gain = math.sqrt(
            echo_power
            * 10 ** (-below_db / 10)
            / (sum(v * v for v in voice) / len(voice))
        )
        stop = [e + int(gain * v) for e, v in zip(echo, voice, strict=True)]
        cases.append(
            run_playback_case(
                f"soft_stop_{below_db}db_under_echo",
                [
                    {"op": "append", "pcm": b64(pcm_bytes(wave[:2400])), "now": 10.0},
                    {"op": "append", "pcm": b64(pcm_bytes(wave[2400:])), "now": 10.0},
                    {"op": "filter", "pcm": b64(pcm_bytes(echo)), "now": 10.21},
                    {"op": "filter", "pcm": b64(pcm_bytes(stop)), "now": 10.21},
                ],
            )
        )

    chunk = b"\x00\x40\x00\x20" * 480
    chunk_echo = b"\x00\x10\x00\x08" * 480
    cases.append(
        run_playback_case(
            "echo_window_expires_and_short_tail",
            [
                {"op": "append", "pcm": b64(chunk), "now": 2.0},
                {"op": "filter", "pcm": b64(chunk_echo), "now": 2.1},
                {"op": "filter", "pcm": b64(chunk_echo), "now": 3.0},
                {"op": "filter", "pcm": b64(chunk_echo[:8]), "now": 3.0},
            ],
        )
    )

    reply = [int(6000 * math.sin(i * 0.05)) for i in range(4800)]
    loud_stop = [int(20000 * math.sin(i * 0.11)) for i in range(960)]
    cases.append(
        run_playback_case(
            "user_voice_louder_than_playback",
            [
                {"op": "append", "pcm": b64(pcm_bytes(reply)), "now": 5.0},
                {"op": "filter", "pcm": b64(pcm_bytes(loud_stop)), "now": 5.1},
            ],
        )
    )

    # Consecutive aligned echo chunks exercise delay tracking and 0.92 threshold.
    echo_a = [x // 5 for x in wave[1000:1480]]
    echo_b = [x // 5 for x in wave[1480:1960]]
    echo_c = [x // 5 for x in wave[1960:2440]]
    cases.append(
        run_playback_case(
            "consecutive_aligned_chunks",
            [
                {"op": "append", "pcm": b64(pcm_bytes(wave)), "now": 1.0},
                {"op": "filter", "pcm": b64(pcm_bytes(echo_a)), "now": 1.25},
                {"op": "filter", "pcm": b64(pcm_bytes(echo_b)), "now": 1.27},
                {"op": "filter", "pcm": b64(pcm_bytes(echo_c)), "now": 1.29},
            ],
        )
    )

    # Packet boundaries, silence, odd length, empty append, future now before playout.
    cases.append(
        run_playback_case(
            "edge_packet_sizes_and_silence",
            [
                {"op": "append", "pcm": b64(b""), "now": 1.0},
                {"op": "append", "pcm": b64(b"\x01\x02\x03"), "now": 1.0},
                {"op": "append", "pcm": b64(pcm_bytes(wave[:2400])), "now": 1.0},
                {"op": "filter", "pcm": b64(bytes(960)), "now": 1.1},
                {"op": "filter", "pcm": b64(pcm_bytes(wave[:479])), "now": 1.1},
                {"op": "filter", "pcm": b64(pcm_bytes(wave[:961])), "now": 1.1},
                {"op": "filter", "pcm": b64(b"\x01" * 961), "now": 1.1},
                {"op": "filter", "pcm": b64(pcm_bytes(wave[:480])), "now": 0.9},
            ],
        )
    )
    return cases


def run_transcript_case(name, window, steps):
    echo = TranscriptEcho(window=window)
    recorded = []
    for step in steps:
        op = step["op"]
        if op == "note":
            echo.note(step["text"], step["now"])
            recorded.append({"op": "note", "text": step["text"], "now": step["now"]})
        elif op == "clear":
            echo.clear()
            recorded.append({"op": "clear"})
        elif op == "is_echo":
            got = echo.is_echo(step["text"], step["now"])
            recorded.append(
                {
                    "op": "is_echo",
                    "text": step["text"],
                    "now": step["now"],
                    "result": got,
                }
            )
    return {"name": name, "window": window, "steps": recorded}


def transcript_cases():
    cases = []
    cases.append(
        run_transcript_case(
            "exact_and_short_replies",
            10.0,
            [
                {
                    "op": "note",
                    "text": "Opening the Downloads folder for you now.",
                    "now": 1.0,
                },
                {
                    "op": "is_echo",
                    "text": "Opening the Downloads folder for you now.",
                    "now": 2.0,
                },
                {"op": "is_echo", "text": "open the Downloads folder", "now": 2.0},
                {"op": "is_echo", "text": "Opening the Downloads", "now": 2.0},
                {"op": "note", "text": "I saved your file.", "now": 3.0},
                {"op": "is_echo", "text": "I saved your file.", "now": 3.5},
                {"op": "note", "text": "Done now.", "now": 4.0},
                {"op": "is_echo", "text": "Done now.", "now": 4.5},
            ],
        )
    )

    cases.append(
        run_transcript_case(
            "stemming_and_person_swaps",
            10.0,
            [
                {
                    "op": "note",
                    "text": "I scrolled down the page and clicked the button.",
                    "now": 1.0,
                },
                {
                    "op": "is_echo",
                    "text": "You scroll down the page and click the button.",
                    "now": 2.0,
                },
                {
                    "op": "note",
                    "text": "I saved your files and copied my notes.",
                    "now": 3.0,
                },
                {
                    "op": "is_echo",
                    "text": "We save our file and copy your note.",
                    "now": 4.0,
                },
                {
                    "op": "note",
                    "text": "I stopped running the tests in this class.",
                    "now": 5.0,
                },
                {
                    "op": "is_echo",
                    "text": "I stopped running the tests in this class.",
                    "now": 6.0,
                },
            ],
        )
    )

    cases.append(
        run_transcript_case(
            "answer_word_prefix_exception",
            10.0,
            [
                {
                    "op": "note",
                    "text": "Should I scroll to the bottom of the page?",
                    "now": 1.0,
                },
                {
                    "op": "is_echo",
                    "text": "Yes, scroll to the bottom of the page.",
                    "now": 2.0,
                },
                {
                    "op": "is_echo",
                    "text": "Okay, scroll to the bottom of the page.",
                    "now": 2.0,
                },
                {
                    "op": "is_echo",
                    "text": "Please scroll to the bottom of the page.",
                    "now": 2.0,
                },
                {
                    "op": "is_echo",
                    "text": "Oui, scroll to the bottom of the page.",
                    "now": 2.0,
                },
                {
                    "op": "is_echo",
                    "text": "Sí, scroll to the bottom of the page.",
                    "now": 2.0,
                },
                {
                    "op": "is_echo",
                    "text": "نعم scroll to the bottom of the page.",
                    "now": 2.0,
                },
                {
                    "op": "note",
                    "text": "Okay, I scrolled to the bottom of the page.",
                    "now": 3.0,
                },
                {
                    "op": "is_echo",
                    "text": "Okay, I scrolled to the bottom of the page.",
                    "now": 4.0,
                },
            ],
        )
    )

    cases.append(
        run_transcript_case(
            "stop_word_immunity",
            10.0,
            [
                {
                    "op": "note",
                    "text": "Should I stop the build and cancel the deployment?",
                    "now": 1.0,
                },
                {
                    "op": "is_echo",
                    "text": "Should I stop the build and cancel the deployment?",
                    "now": 2.0,
                },
                {
                    "op": "note",
                    "text": "I never mind waiting for the download.",
                    "now": 3.0,
                },
                {
                    "op": "is_echo",
                    "text": "I never mind waiting for the download.",
                    "now": 4.0,
                },
                {
                    "op": "note",
                    "text": "今すぐすべての操作を停止してください。",
                    "now": 5.0,
                },
                {
                    "op": "is_echo",
                    "text": "今すぐすべての操作を停止してください。",
                    "now": 6.0,
                },
            ],
        )
    )

    cases.append(
        run_transcript_case(
            "window_expiry_keep_limit_and_clear",
            10.0,
            [
                {
                    "op": "note",
                    "text": "This is the first remembered reply.",
                    "now": 1.0,
                },
                {
                    "op": "is_echo",
                    "text": "This is the first remembered reply.",
                    "now": 11.0,
                },
                {
                    "op": "is_echo",
                    "text": "This is the first remembered reply.",
                    "now": 11.01,
                },
                *[
                    {
                        "op": "note",
                        "text": f"Remembered message number {i} for the queue.",
                        "now": 20.0 + i * 0.1,
                    }
                    for i in range(9)
                ],
                {
                    "op": "is_echo",
                    "text": "Remembered message number 0 for the queue.",
                    "now": 21.0,
                },
                {
                    "op": "is_echo",
                    "text": "Remembered message number 1 for the queue.",
                    "now": 21.0,
                },
                {
                    "op": "is_echo",
                    "text": "Remembered message number 8 for the queue.",
                    "now": 21.0,
                },
                {"op": "clear"},
                {
                    "op": "is_echo",
                    "text": "Remembered message number 8 for the queue.",
                    "now": 21.5,
                },
            ],
        )
    )

    cases.append(
        run_transcript_case(
            "cjk_punctuation_and_noise_tags",
            10.0,
            [
                {
                    "op": "note",
                    "text": "ダウンロードフォルダを開きました。",
                    "now": 1.0,
                },
                {
                    "op": "is_echo",
                    "text": "ダウンロードフォルダを開きました。",
                    "now": 2.0,
                },
                {
                    "op": "note",
                    "text": "[BLANK_AUDIO] I opened the user’s settings window (music).",
                    "now": 3.0,
                },
                {
                    "op": "is_echo",
                    "text": "I opened the user's settings window.",
                    "now": 4.0,
                },
                {
                    "op": "note",
                    "text": "We searched for (2024) revenue reports.",
                    "now": 5.0,
                },
                {
                    "op": "is_echo",
                    "text": "We searched for (2024) revenue reports.",
                    "now": 6.0,
                },
            ],
        )
    )
    return cases


def utterance_cases():
    inputs = [
        "[BLANK_AUDIO]",
        "(coughs)",
        "(2)",
        "（音楽）",
        "［無音］",
        "【拍手】",
        " Open the notes. [BLANK_AUDIO]",
        "(coughs) open  mail ♪",
        "search for (2024) revenue",
        "translate (hello)",
        "open the report (final draft) please",
        "（音楽）こんにちは",
        "افتح الملاحظات",
        "Stop.",
        "stop (2)",
        "(clears throat) Stop.",
        "（停止）",
        "【停止】",
        "［停止］",
        "stop, stop!",
        "Arrête !",
        "stop the timer",
        "Stop and check mail",
    ]
    return [
        {
            "text": text,
            "clean": clean_transcript(text),
            "is_stop": is_stop(text),
        }
        for text in inputs
    ]


def main():
    out = {
        "playback": playback_cases(),
        "transcript": transcript_cases(),
        "utterance": utterance_cases(),
    }
    Path(sys.argv[1]).write_text(
        json.dumps(out, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    print(
        len(out["playback"]),
        "playback cases,",
        len(out["transcript"]),
        "transcript cases,",
        len(out["utterance"]),
        "utterance cases",
    )


main()
