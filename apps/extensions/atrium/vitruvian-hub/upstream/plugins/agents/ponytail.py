"""What the Ponytail plugin for Claude Code records per session in its task ledger: tests, agent time, tokens and level."""

import csv
import os
import re
import time
from pathlib import Path

_cache = {}
_listing = [-60.0, {}]


def _folder():
    return Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "ponytail" / "band"


def _number(value):
    try:
        return float(value)
    except (TypeError, ValueError):
        return 0.0


def _tests(text):
    found = re.match(r"\s*(\d*)\s*(passed|failed)", str(text))
    if found:
        return {"state": "pass" if found.group(2) == "passed" else "fail", "n": int(found.group(1) or 0)}
    return {"state": "stale" if "stale" in str(text) else "none", "n": 0}


def _rows(file):
    stamp = file.stat().st_mtime
    if _cache.get(file, (0,))[0] != stamp:
        with open(file, encoding="utf-8", newline="") as f:
            _cache[file] = (stamp, list(csv.DictReader(f)))
    return _cache[file][1]


def _ledger(name):
    direct = _folder() / name
    if direct.exists():
        return direct
    if time.monotonic() - _listing[0] > 30:
        try:
            _listing[:] = [time.monotonic(), {f.name.lower(): f for f in _folder().iterdir()}]
        except OSError:
            _listing[:] = [time.monotonic(), {}]
    return _listing[1][name]


def find(cwd, session):
    """The ledger row of a Claude session, or None when Ponytail isn't installed or hasn't booked it yet."""
    name = re.sub(r"[^\w.-]", "_", cwd, flags=re.ASCII).lower() + ".csv"
    try:
        file = _ledger(name)
        row = next((r for r in reversed(_rows(file)) if str(r.get("key") or "").startswith(session[:8] + "-")), None)
    except (OSError, KeyError, StopIteration, csv.Error, UnicodeDecodeError):
        return None
    if not row:
        return None
    return {"tests": _tests(row.get("tests")), "minutes": round(_number(row.get("agent_minutes")), 1),
            "tokens": int(_number(row.get("tokens_total"))), "out": int(_number(row.get("tokens_output"))),
            "level": str(row.get("level") or "")[:12], "cost": round(_number(row.get("cost_usd")), 2)}
