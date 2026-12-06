import difflib
import json
import re

MAX_DIFF = 60_000
MAX_LINES = 3000
PATCH_FILE = re.compile(r"\*\*\* (Add|Update|Delete) File: (.+)")


def _text(args, *keys):
    return next((args[key] for key in keys if isinstance(args.get(key), str)), None)


def _diff(old, new):
    old, new = old.splitlines(), new.splitlines()
    if len(old) > MAX_LINES or len(new) > MAX_LINES:
        return ["-" + line for line in old] + ["+" + line for line in new]
    return list(difflib.unified_diff(old, new, lineterm="", n=2))[2:]


def from_tool(tool_input, tool_response=None):
    args = tool_input if isinstance(tool_input, dict) else {}
    response = tool_response if isinstance(tool_response, dict) else {}
    patch = patch_text(_text(args, "patch", "input"))
    if patch:
        return from_patch(patch)
    file = _text(args, "file_path", "filePath", "path") or _text(response, "filePath")
    if not file:
        return []
    hunks = response.get("structuredPatch")
    if isinstance(hunks, list) and hunks:
        lines = []
        for hunk in hunks:
            if isinstance(hunk, dict) and isinstance(hunk.get("lines"), list):
                lines.append(
                    f"@@ -{hunk.get('oldStart')},{hunk.get('oldLines')} +{hunk.get('newStart')},{hunk.get('newLines')} @@"
                )
                lines += [line for line in hunk["lines"] if isinstance(line, str)]
        return [(file, lines)]
    pairs = [
        (
            _text(e, "old_string", "oldString", "old_str") or "",
            _text(e, "new_string", "newString", "new_str") or "",
        )
        for e in args.get("edits") or []
        if isinstance(e, dict)
    ]
    old, new = (
        _text(args, "old_string", "oldString", "old_str"),
        _text(args, "new_string", "newString", "new_str"),
    )
    if old is not None or new is not None:
        pairs.append((old or "", new or ""))
    content = _text(args, "content", "file_text")
    if not pairs and content is not None:
        pairs.append(("", content))
    return (
        [(file, [line for old, new in pairs for line in _diff(old, new)])]
        if pairs
        else []
    )


def patch_text(value):
    if not isinstance(value, str) or "*** Begin Patch" not in value:
        return None
    start = value.index("*** Begin Patch")
    end = value.find("*** End Patch", start)
    end = len(value) if end < 0 else end + len("*** End Patch")
    if "\n" in value[start : start + 40]:
        return value[start:end]
    quote = value.rfind('"', 0, start)
    try:
        return json.loads(value[quote:end] + '"')
    except ValueError:
        return value[start:end].replace("\\n", "\n")


def from_patch(text):
    files = []
    for line in text.splitlines():
        match = PATCH_FILE.match(line)
        if match:
            files.append((match.group(2).strip(), []))
        elif files and not line.startswith("*** "):
            files[-1][1].append(line)
    return files


def summary(lines):
    added = sum(line.startswith("+") for line in lines)
    removed = sum(line.startswith("-") for line in lines)
    text = "\n".join(lines)
    return added, removed, text[:MAX_DIFF], len(text) > MAX_DIFF
