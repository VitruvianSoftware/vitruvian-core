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

"""Local CLI quota readers for Claude Code and Antigravity (Vitruvian Hub only)."""

from datetime import datetime
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import threading

OPT_OUT_ENV = (
    "DISABLE_TELEMETRY",
    "DISABLE_ERROR_REPORTING",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
)
NETWORK_ENV = (
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "NODE_EXTRA_CA_CERTS",
)

_ANTIGRAVITY_BUCKETS = {
    "gemini-5h": "gemini_five_hour",
    "gemini-weekly": "gemini_seven_day",
    "3p-5h": "claude_gpt_five_hour",
    "3p-weekly": "claude_gpt_seven_day",
}


class UsageStale(Exception):
    """Raised when a CLI reports that account credentials need sign-in or returned no active windows."""


def _is_number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _epoch(value):
    if value is None or isinstance(value, bool):
        return 0
    if isinstance(value, (int, float)):
        return int(value) if value > 0 else 0
    try:
        ts = int(datetime.fromisoformat(str(value).replace("Z", "+00:00")).timestamp())
        return ts if ts > 0 else 0
    except ValueError:
        return 0


def _clean_base_env():
    try:
        from dashhub.xdg import clean_env

        return clean_env()
    except ImportError:
        env = dict(os.environ)
        if sys.platform == "darwin":
            home = Path.home()
            paths = [p for p in env.get("PATH", "").split(os.pathsep) if p]
            for folder in (
                "/opt/homebrew/bin",
                "/usr/local/bin",
                str(home / ".local" / "bin"),
                "/usr/bin",
                "/bin",
                "/usr/sbin",
                "/sbin",
            ):
                if folder not in paths:
                    paths.append(folder)
            env["PATH"] = os.pathsep.join(paths)
        return env


def _first_executable(candidates):
    for path in candidates:
        if path and os.path.isfile(path) and os.access(path, os.X_OK):
            return path
    return None


def find_claude(home=None, search_path=None):
    base_home = Path(home) if home is not None else Path.home()
    path_arg = search_path if search_path is not None else _clean_base_env().get("PATH")
    found = shutil.which("claude", path=path_arg)
    if found and os.path.isfile(found) and os.access(found, os.X_OK):
        return found
    candidates = [
        str(base_home / ".local" / "bin" / "claude"),
        str(base_home / ".claude" / "local" / "claude"),
        "/opt/homebrew/bin/claude",
        "/usr/local/bin/claude",
        str(base_home / ".bun" / "bin" / "claude"),
        str(base_home / ".npm-global" / "bin" / "claude"),
        str(base_home / "Library" / "pnpm" / "claude"),
        str(base_home / ".local" / "share" / "pnpm" / "claude"),
        str(base_home / ".volta" / "bin" / "claude"),
    ]
    return _first_executable(candidates)


def find_agy(home=None, search_path=None):
    base_home = Path(home) if home is not None else Path.home()
    path_arg = search_path if search_path is not None else _clean_base_env().get("PATH")
    found = shutil.which("agy", path=path_arg)
    if found and os.path.isfile(found) and os.access(found, os.X_OK):
        return found
    candidates = [
        str(base_home / ".local" / "bin" / "agy"),
        "/opt/homebrew/bin/agy",
        "/usr/local/bin/agy",
    ]
    return _first_executable(candidates)


def claude_env(base=None, home=None):
    source = dict(base) if base is not None else _clean_base_env()
    base_home = Path(home) if home is not None else Path.home()
    env = {
        k: v
        for k, v in source.items()
        if k in OPT_OUT_ENV
        or k == "CLAUDE_CONFIG_DIR"
        or (not k.startswith("CLAUDE_") and not k.startswith("ANTHROPIC_"))
    }
    env.pop("CLAUDECODE", None)
    env["DISABLE_AUTOUPDATER"] = "1"
    config_dir = Path(env.get("CLAUDE_CONFIG_DIR") or (base_home / ".claude"))
    settings_path = config_dir / "settings.json"
    try:
        settings = json.loads(settings_path.read_text("utf-8"))
    except (OSError, ValueError):
        settings = {}
    settings_env = settings.get("env") if isinstance(settings, dict) else None
    if isinstance(settings_env, dict):
        for key in OPT_OUT_ENV + NETWORK_ENV:
            if key not in settings_env:
                continue
            val = settings_env[key]
            if isinstance(val, str):
                env[key] = val
            elif isinstance(val, bool):
                env[key] = "true" if val else "false"
            elif isinstance(val, (int, float)):
                env[key] = str(val)
    return env


def parse_claude_usage(result):
    if not isinstance(result, dict) or result.get("rate_limits_available") is not True:
        raise UsageStale()
    limits = result.get("rate_limits")
    if not isinstance(limits, dict):
        limits = {}

    usage = {}
    for key in ("five_hour", "seven_day", "seven_day_opus", "seven_day_sonnet"):
        window = limits.get(key)
        if isinstance(window, dict) and _is_number(window.get("utilization")):
            usage[key] = {
                "pct": round(window["utilization"]),
                "resets_at": _epoch(window.get("resets_at")),
            }

    for entry in limits.get("limits") or []:
        if not isinstance(entry, dict) or not _is_number(entry.get("percent")):
            continue
        group = entry.get("group")
        kind = str(entry.get("kind") or "")
        if group == "session" or "five_hour" in kind or "session" in kind:
            if "five_hour" not in usage:
                usage["five_hour"] = {
                    "pct": round(entry["percent"]),
                    "resets_at": _epoch(entry.get("resets_at")),
                }
        elif group == "weekly" and entry.get("scope") is None and kind != "weekly_scoped":
            if "seven_day" not in usage:
                usage["seven_day"] = {
                    "pct": round(entry["percent"]),
                    "resets_at": _epoch(entry.get("resets_at")),
                }

    extra = limits.get("extra_usage")
    if (
        isinstance(extra, dict)
        and extra.get("is_enabled")
        and _is_number(extra.get("utilization"))
    ):
        now = datetime.now()
        month = datetime(now.year + now.month // 12, now.month % 12 + 1, 1)
        usage["spend_limit"] = {
            "pct": round(extra["utilization"]),
            "resets_at": int(month.timestamp()),
        }

    if not any(isinstance(v, dict) for v in usage.values()):
        raise UsageStale()

    sub = result.get("subscription_type")
    if isinstance(sub, str) and sub.strip():
        usage["plan"] = sub.strip()
    return usage


def _kill_proc(proc):
    try:
        proc.kill()
    except OSError:
        pass


def claude_cli(_version="", timeout=20, executable=None, home=None):
    exe = executable or find_claude(home=home)
    if not exe:
        raise OSError("claude not found")

    flags = subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0
    args = [
        exe,
        "--print",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--no-session-persistence",
        "--tools",
        "",
        "--strict-mcp-config",
        "--mcp-config",
        '{"mcpServers":{}}',
        "--setting-sources",
        "",
        "--settings",
        '{"disableAllHooks":true}',
    ]
    proc = subprocess.Popen(
        args,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        env=claude_env(home=home),
        start_new_session=True,
        creationflags=flags,
    )
    timed_out = threading.Event()

    def on_timeout():
        timed_out.set()
        _kill_proc(proc)

    timer = threading.Timer(timeout, on_timeout)
    timer.daemon = True
    timer.start()

    def ask(request_id, payload):
        line = json.dumps({"type": "control_request", "request_id": request_id, "request": payload}) + "\n"
        proc.stdin.write(line.encode("utf-8"))
        proc.stdin.flush()
        while True:
            raw = proc.stdout.readline()
            if not raw:
                if timed_out.is_set():
                    raise TimeoutError("claude get_usage timed out")
                raise OSError("claude closed stream")
            try:
                msg = json.loads(raw)
            except ValueError:
                continue
            if msg.get("type") != "control_response":
                continue
            resp = msg.get("response")
            if isinstance(resp, dict) and resp.get("request_id") == request_id:
                return resp

    try:
        init_resp = ask("1", {"subtype": "initialize"})
        if init_resp.get("subtype") != "success":
            raise OSError(str(init_resp.get("error") or "claude initialize failed"))
        usage_resp = ask("2", {"subtype": "get_usage", "skip_behaviors": True})
        if usage_resp.get("subtype") != "success":
            err = str(usage_resp.get("error") or "").lower()
            if any(tok in err for tok in ("auth", "login", "sign in", "signin")):
                raise UsageStale()
            raise OSError(str(usage_resp.get("error") or "claude get_usage failed"))
        return parse_claude_usage(usage_resp.get("response") or {})
    finally:
        timer.cancel()
        try:
            if proc.stdin:
                proc.stdin.close()
        except OSError:
            pass
        if proc.poll() is None:
            try:
                proc.terminate()
                proc.wait(timeout=2)
            except (OSError, subprocess.TimeoutExpired):
                _kill_proc(proc)
                try:
                    proc.wait(timeout=2)
                except (OSError, subprocess.TimeoutExpired):
                    pass


def _map_antigravity_bucket(bucket_id):
    lowered = bucket_id.lower()
    if lowered in _ANTIGRAVITY_BUCKETS:
        return _ANTIGRAVITY_BUCKETS[lowered]
    for suffix, mapped in _ANTIGRAVITY_BUCKETS.items():
        if suffix in lowered:
            return mapped
    return re.sub(r"[^a-z0-9_]+", "_", lowered).strip("_")[:60]


def parse_antigravity_usage(raw_text):
    text = raw_text.decode("utf-8", "replace") if isinstance(raw_text, (bytes, bytearray)) else str(raw_text)
    data = None
    try:
        data = json.loads(text)
    except ValueError:
        start = text.find("{")
        end = text.rfind("}")
        if start != -1 and end > start:
            try:
                data = json.loads(text[start : end + 1])
            except ValueError:
                data = None
    if not isinstance(data, dict):
        raise ValueError("invalid agy usage JSON")

    groups = None
    command = data.get("command")
    if isinstance(command, dict) and isinstance(command.get("data"), dict):
        groups = command["data"].get("groups")
    if groups is None and isinstance(data.get("response"), dict):
        groups = data["response"].get("groups")
    if groups is None:
        groups = data.get("groups")
    if not isinstance(groups, list):
        raise ValueError("missing groups in agy usage JSON")

    usage = {}
    for group in groups:
        if not isinstance(group, dict):
            continue
        buckets = group.get("buckets")
        if not isinstance(buckets, list):
            continue
        for bucket in buckets:
            if not isinstance(bucket, dict):
                continue
            bucket_id = bucket.get("id") or bucket.get("bucketId")
            if not isinstance(bucket_id, str) or not bucket_id.strip():
                continue
            raw_rem = bucket.get("remaining_fraction")
            if raw_rem is None:
                raw_rem = bucket.get("remainingFraction")
            if not _is_number(raw_rem):
                continue
            remaining = max(0.0, min(1.0, float(raw_rem)))
            key = _map_antigravity_bucket(bucket_id.strip())
            if not key:
                continue
            reset_raw = bucket.get("reset_time")
            if reset_raw is None:
                reset_raw = bucket.get("resetTime")
            usage[key] = {
                "pct": round((1.0 - remaining) * 100),
                "resets_at": _epoch(reset_raw),
            }
    return usage


def antigravity_cli(_version="", timeout=15, executable=None, home=None):
    exe = executable or find_agy(home=home)
    if not exe:
        raise OSError("agy not found")
    flags = subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0
    done = subprocess.run(
        [exe, "usage", "--json"],
        capture_output=True,
        text=True,
        timeout=timeout,
        env=_clean_base_env(),
        stdin=subprocess.DEVNULL,
        creationflags=flags,
    )
    if done.returncode != 0 or not done.stdout.strip():
        raise OSError((done.stderr or done.stdout or f"agy exited {done.returncode}").strip()[:200])
    return parse_antigravity_usage(done.stdout)
