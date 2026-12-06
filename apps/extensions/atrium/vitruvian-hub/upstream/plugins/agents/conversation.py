import json
import os
import re

from . import tools

MAX_BYTES = 6 << 20
MAX_ENTRIES = 150
TEXT = 3000
RESULT = 600
HIDDEN = (
    "<environment_context>",
    "<user_instructions>",
    "<permissions",
    "# AGENTS.md",
    "<system-reminder>",
    "<external_",
    "<command-",
    "<local-command",
    "<task-notification>",
    "<turn_aborted>",
    "<subagent_notification>",
)
EXIT = re.compile(r"(?:exit code|exited with code)[:\s]+(-?\d+)", re.I)
TAGS = re.compile(
    r"<(system-reminder|command-[\w-]+|local-command-[\w-]+|ide_[\w-]+)>.*?</\1>", re.S
)


def _result_text(content):
    if isinstance(content, list):
        content = "\n".join(
            str(block.get("text", "")) for block in content if isinstance(block, dict)
        )
    return str(content or "").strip()[:RESULT]


def codex_output(output):
    """Return (text, failed) for a Codex tool output."""
    failed = False
    if isinstance(output, str) and output.startswith("{"):
        try:
            parsed = json.loads(output)
            if isinstance(parsed, dict):
                code = (
                    (parsed.get("metadata") or {}).get("exit_code")
                    if isinstance(parsed.get("metadata"), dict)
                    else None
                )
                failed = isinstance(code, int) and code != 0
                output = parsed.get("output", output)
        except ValueError:
            pass
    if isinstance(output, dict):
        output = output.get("content") or output.get("output")
    text = _result_text(output)
    match = EXIT.search(text[:300])
    return text, failed or bool(match and match.group(1) != "0")


def _tool(name, args, call_id, cwd):
    found = tools.describe(name, args, cwd)
    if not found:
        return None
    title, sub, icon = found
    return {
        "role": "tool",
        "id": str(call_id or ""),
        "name": str(name)[:60],
        "text": title[:300],
        "sub": sub[:300],
        "icon": icon,
        "state": "running",
    }


def _claude(o, cwd=""):
    message = o.get("message") if isinstance(o.get("message"), dict) else {}
    role, content = message.get("role") or o.get("type"), message.get("content")
    if role not in ("user", "assistant"):
        return
    if isinstance(content, str):
        if content.strip() and not content.lstrip().startswith(HIDDEN):
            yield {"role": role, "text": content[:TEXT]}
        return
    for block in content if isinstance(content, list) else ():
        kind = block.get("type") if isinstance(block, dict) else None
        if (
            kind == "text"
            and str(block.get("text", "")).strip()
            and not block["text"].lstrip().startswith(HIDDEN)
        ):
            yield {"role": role, "text": block["text"][:TEXT]}
        elif kind == "thinking" and str(block.get("thinking", "")).strip():
            yield {"role": "thinking", "text": block["thinking"][:TEXT]}
        elif kind == "tool_use":
            entry = _tool(
                block.get("name", ""), block.get("input"), block.get("id"), cwd
            )
            if entry:
                yield entry
        elif kind == "tool_result":
            yield {
                "role": "result",
                "id": str(block.get("tool_use_id") or ""),
                "text": _result_text(block.get("content")),
                "error": bool(block.get("is_error")),
            }


def _codex(o, cwd=""):
    if o.get("type") != "response_item" or not isinstance(o.get("payload"), dict):
        return
    p = o["payload"]
    kind = p.get("type")
    if kind == "message" and p.get("role") in ("user", "assistant"):
        text = "\n".join(
            str(c.get("text", ""))
            for c in p.get("content") or []
            if isinstance(c, dict)
        ).strip()
        if text and not text.lstrip().startswith(HIDDEN):
            yield {"role": p["role"], "text": text[:TEXT]}
    elif kind == "reasoning":
        text = "\n".join(
            str(c.get("text", ""))
            for c in p.get("summary") or []
            if isinstance(c, dict)
        ).strip()
        if text:
            yield {"role": "thinking", "text": text[:TEXT]}
    elif kind in ("function_call", "custom_tool_call", "local_shell_call"):
        entry = _tool(
            p.get("name") or "shell",
            p.get("arguments") or p.get("input") or p.get("action"),
            p.get("call_id"),
            cwd,
        )
        if entry:
            yield entry
    elif kind in ("function_call_output", "custom_tool_call_output"):
        text, failed = codex_output(p.get("output"))
        yield {
            "role": "result",
            "id": str(p.get("call_id") or ""),
            "text": text,
            "error": failed,
        }


def _link(found, calls, early):
    """Attach results to their call by id. A result that comes before its call waits in `early`."""
    for e in found:
        if e["role"] == "tool":
            if e["id"] and e["id"] in calls:
                continue
            calls[e["id"]] = e
            if e["id"] in early:
                _finish(e, early.pop(e["id"]))
            yield e
        elif e["role"] == "result" and e.get("id"):
            call = calls.get(e["id"])
            if call:
                _finish(call, e)
            else:
                early[e["id"]] = e
        else:
            yield e


def _finish(call, result):
    call.update(state="error" if result["error"] else "done", result=result["text"])


def read(path, cwd=""):
    size = os.path.getsize(path)
    with open(path, "rb") as f:
        first = f.readline(1 << 20)
        if size > MAX_BYTES:
            f.seek(size - MAX_BYTES)
            f.readline()
        body = f.read()
    entries, opening, said, calls, early = [], [], set(), {}, {}
    for n, raw in enumerate(
        [first, *body.split(b"\n")] if size > MAX_BYTES else (first + body).split(b"\n")
    ):
        try:
            o = json.loads(raw)
        except ValueError:
            continue
        if not isinstance(o, dict):
            continue
        found = [
            e
            for e in _link(
                _codex(o, cwd) if "payload" in o else _claude(o, cwd), calls, early
            )
            if not (
                e["role"] == "user"
                and e["text"].strip()[:200] in said
                or said.add(e["text"].strip()[:200])
            )
        ]
        if n == 0 and size > MAX_BYTES:
            opening = found[:1]
        else:
            entries.extend(found)
    cut = len(entries) > MAX_ENTRIES or bool(opening)
    task = opening or [e for e in entries[:3] if e["role"] == "user"][:1]
    entries = entries[-MAX_ENTRIES:]
    if task and task[0] not in entries:
        entries = task + entries
    return entries, cut


def first_words(text, limit=80):
    text = " ".join(TAGS.sub(" ", str(text or "")).split())
    return text if len(text) <= limit else text[: limit - 1].rstrip() + "…"


def _user_text(o):
    if "payload" in o:
        p = o["payload"] if isinstance(o["payload"], dict) else {}
        is_user, content = (
            o.get("type") == "response_item"
            and p.get("type") == "message"
            and p.get("role") == "user",
            p.get("content"),
        )
    else:
        message = o.get("message") if isinstance(o.get("message"), dict) else {}
        is_user, content = message.get("role") == "user", message.get("content")
    if not is_user:
        return ""
    if isinstance(content, list):
        content = "\n".join(
            str(c.get("text", ""))
            for c in content
            if isinstance(c, dict) and c.get("type") in ("text", "input_text")
        )
    return TAGS.sub(" ", str(content or "")).strip()


def first_user(lines):
    """First words of the first real user message, without the reminders and command tags the agents add."""
    for raw in lines:
        try:
            o = json.loads(raw)
        except ValueError:
            continue
        text = _user_text(o) if isinstance(o, dict) else ""
        if text and not text.startswith(HIDDEN):
            return first_words(text)
    return None


def scan(path, state=None):
    """Read what was added to a Claude transcript since the last call and update its title and token state."""
    state = dict(state or {"offset": 0})
    size = os.path.getsize(path)
    if size < state["offset"]:
        state = {"offset": 0}
    with open(path, "rb") as f:
        f.seek(state["offset"])
        chunk = f.read(size - state["offset"])
    end = chunk.rfind(b"\n") + 1
    state["offset"] += end
    for raw in chunk[:end].split(b"\n"):
        title = b'-title"' in raw or b'"summary"' in raw
        user = not state.get("first") and b'"user"' in raw
        usage = b'"usage"' in raw and b'"assistant"' in raw
        if not (title or user or usage):
            continue
        try:
            o = json.loads(raw)
        except ValueError:
            continue
        if not isinstance(o, dict):
            continue
        kind = o.get("type")
        if kind == "custom-title" and isinstance(o.get("customTitle"), str):
            state["custom"] = o["customTitle"]
        elif kind == "ai-title" and isinstance(o.get("aiTitle"), str):
            state["ai"] = o["aiTitle"]
        elif kind == "summary" and isinstance(o.get("summary"), str):
            state["summary"] = o["summary"]
        elif user:
            state["first"] = first_user([raw])
        elif usage and not o.get("isSidechain"):
            message = o.get("message") if isinstance(o.get("message"), dict) else {}
            if isinstance(message.get("usage"), dict):
                state["usage"], state["model"] = (
                    message["usage"],
                    str(message.get("model") or ""),
                )
    return state


def title_of(state):
    found = next(
        (
            state.get(k)
            for k in ("custom", "ai", "summary", "first")
            if (state.get(k) or "").strip()
        ),
        "",
    )
    return found.strip()[:120]


def context(usage, model="", size=None):
    """Context used by the last assistant message, as {used, size, pct}."""
    if not isinstance(usage, dict):
        return None
    used = sum(
        int(usage.get(k) or 0)
        for k in (
            "input_tokens",
            "cache_creation_input_tokens",
            "cache_read_input_tokens",
        )
    )
    size = int(
        size or (1_000_000 if "1m" in str(model).lower() or used > 200_000 else 200_000)
    )
    return (
        {"used": used, "size": size, "pct": min(100, round(used * 100 / size))}
        if used
        else None
    )
