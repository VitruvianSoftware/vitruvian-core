import http.client
import json
import os
import socket
import sys


def language():
    try:
        with open(os.path.join(os.path.dirname(os.path.dirname(os.path.realpath(__file__))), "settings.json"), encoding="utf-8") as file:
            chosen = json.load(file).get("language", "en")
    except (OSError, ValueError, AttributeError):
        chosen = "en"
    return chosen if chosen != "auto" else (os.environ.get("LC_ALL") or os.environ.get("LC_MESSAGES") or os.environ.get("LANG") or "")[:2]


def chained(raw):
    if len(sys.argv) < 3:
        return False
    import base64
    import shutil
    import subprocess

    try:
        original = json.loads(base64.urlsafe_b64decode(sys.argv[2]))["command"]
    except (IndexError, ValueError, KeyError, TypeError):
        return False
    bash = shutil.which("bash") if sys.platform == "win32" else None
    run = [bash, "-c", original] if bash else original
    flags = subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0
    try:
        done = subprocess.run(run, input=raw.encode("utf-8"), capture_output=True, shell=not bash, timeout=10, creationflags=flags)
    except (OSError, subprocess.SubprocessError):
        return False
    sys.stdout.write(done.stdout.decode("utf-8", "replace"))
    return True


# Claude Code speaks UTF-8, and Python on Windows would use the code page of the PC.
raw = sys.stdin.buffer.read().decode("utf-8-sig", "replace")
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
answered = {}
port = sys.argv[1] if len(sys.argv) > 1 else "47615"
body = raw
if os.environ.get("CLAUDE_CONFIG_DIR"):
    try:
        body = json.dumps({**json.loads(raw), "config_dir": os.environ["CLAUDE_CONFIG_DIR"][:1024]})
    except (ValueError, TypeError):
        pass
conn = None
try:
    conn = http.client.HTTPConnection("127.0.0.1", int(port), timeout=1)
    conn.request("POST", "/p/agents/statusline", body=body.encode("utf-8"), headers={"Content-Type": "application/json"})
    raw_answered = conn.getresponse().read()
    if raw_answered:
        answered = json.loads(raw_answered)
except Exception:
    pass
finally:
    if conn is not None:
        conn.close()

if not chained(raw):
    try:
        data = json.loads(raw)
        parts = [(data.get("model") or {}).get("display_name", "")]
        limits = data.get("rate_limits") or {}
        week = "7 j" if (answered.get("language") or language()) == "fr" else "7 d"
        for key, label in (("five_hour", "5 h"), ("seven_day", week)):
            if key in limits:
                parts.append(f"{label}: {round(limits[key]['used_percentage'])} %")
        print("  ".join(p for p in parts if p))
    except Exception:
        pass
