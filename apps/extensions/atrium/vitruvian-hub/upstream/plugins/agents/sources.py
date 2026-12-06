"""Session files written by Copilot CLI and Gemini CLI, read only."""

import glob
import hashlib
import json
import os
from pathlib import Path

from .conversation import first_words


def copilot_folder(sid):
    return Path.home() / ".copilot" / "session-state" / sid


def simple_yaml(text):
    """Top-level `key: value` pairs and `key: |-` blocks. Enough for workspace.yaml."""
    found, block = {}, None
    for line in text.splitlines():
        if block and (line.startswith(" ") or not line.strip()):
            found[block].append(line.strip())
            continue
        block = None
        key, sep, value = line.partition(":")
        if not sep or line.startswith((" ", "#")):
            continue
        value = value.strip()
        if value in ("|", "|-", ">", ">-"):
            block = key.strip()
            found[block] = []
        else:
            found[key.strip()] = value.strip("'\"")
    return {
        k: "\n".join(v).strip() if isinstance(v, list) else v for k, v in found.items()
    }


def copilot_workspace(sid):
    try:
        data = simple_yaml((copilot_folder(sid) / "workspace.yaml").read_text("utf-8"))
    except OSError:
        return None
    return {
        "title": first_words(data.get("name", "")),
        "named": data.get("user_named") == "true",
        "cwd": data.get("cwd", ""),
        "branch": data.get("branch", ""),
        "repo": data.get("repository", ""),
    }


def gemini_home():
    return Path(os.environ.get("GEMINI_CLI_HOME") or Path.home()) / ".gemini"


def gemini_chat(sid, cwd):
    home = gemini_home()
    folders = []
    try:
        projects = (
            json.loads((home / "projects.json").read_text("utf-8")).get("projects")
            or {}
        )
        if isinstance(projects.get(cwd), str):
            folders.append(projects[cwd])
    except (OSError, ValueError, AttributeError):
        pass
    folders.append(hashlib.sha256(str(cwd).encode()).hexdigest())
    for folder in folders:
        found = glob.glob(
            str(
                home
                / "tmp"
                / glob.escape(folder)
                / "chats"
                / f"session-*-{glob.escape(sid[:8])}.json*"
            )
        )
        if found:
            return max(found, key=os.path.getmtime)
    return None


def _text(content):
    if isinstance(content, list):
        return " ".join(
            str(part.get("text", "")) for part in content if isinstance(part, dict)
        )
    return str(content or "")


def gemini_title(path):
    with open(path, "rb") as f:
        raw = f.read(8 << 20)
    if path.endswith(".jsonl"):
        records = []
        for line in raw.split(b"\n"):
            try:
                records.append(json.loads(line))
            except ValueError:
                continue
    else:
        data = json.loads(raw)
        records = (
            [data, *(data.get("messages") or [])] if isinstance(data, dict) else []
        )
    records = [r for r in records if isinstance(r, dict)]
    summary = next(
        (
            r["summary"]
            for r in reversed(records)
            if isinstance(r.get("summary"), str) and r["summary"].strip()
        ),
        "",
    )
    first = next(
        (
            first_words(_text(r.get("content")))
            for r in records
            if r.get("type") == "user" and _text(r.get("content")).strip()
        ),
        "",
    )
    return first_words(summary, 120) if summary else first
