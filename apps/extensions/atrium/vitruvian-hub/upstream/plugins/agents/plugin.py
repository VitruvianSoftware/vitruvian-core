import asyncio
import glob
import json
import math
import os
import re
import sqlite3
import subprocess
import sys
import time
import uuid
from pathlib import Path
from datetime import datetime

from aiohttp import web

from dashhub.api import Plugin, field
from dashhub.paths import read_json, write_json
from collections import OrderedDict

from dashhub.xdg import clean_env
from . import accounts, approvals, chats, codex_app, conversation, edits, ponytail, sources, tools
from .approval_hook import APPROVERS
from .install import AGENTS, change_hooks, hook_status, refresh

LOCAL = {"127.0.0.1", "::1"}
ORDER = ["approval", "waiting", "error", "working", "done", "idle", "ended"]
KEEP = 12 * 3600
NAMES = {"claude": "Claude", "codex": "Codex", "copilot": "Copilot", "gemini": "Gemini", "cursor": "Cursor",
         "muse": "Muse", "antigravity": "Antigravity", "opencode": "OpenCode", "amp": "Amp", "hermes": "Hermes"}
APPROVAL_TIMEOUT = 45
RESOLVED_KEEP = 20
PUBLIC_FIELDS = ("id", "kind", "tool", "app", "project", "expires", "since")
PRIVATE_SESSION = ("log", "subagents", "files", "cwd")
ASK_TIMEOUT = 600
SILENT = 600
USAGE_FRESH = 3600
QUOTA_WINDOWS = [["all", "agents.both_windows"], ["five_hour", "agents.5_hours"], ["seven_day", "agents.7_days"]]
USAGE_SILENT = 600
ACCOUNTS = {"claude": 1800, "codex": 1800, "gemini": 300}
MAX_DIFFS = 200
CODEX_ID = re.compile(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$", re.I)
CLAUDE_EVENTS = {
    "SessionStart": "idle", "UserPromptSubmit": "working", "PreToolUse": "working", "PostToolUse": "working",
    "PostToolUseFailure": "working", "PermissionDenied": "working", "PermissionRequest": "approval",
    "PermissionReplied": "working", "Stop": "done", "StopFailure": "error",
    "Elicitation": "waiting", "ElicitationResult": "working", "PreCompact": "working", "PostCompact": "working",
}
TURN_EVENTS = {"UserPromptSubmit", "Stop", "StopFailure", "SubagentStop", "PermissionReplied"}
TOOL_DONE = {"PostToolUse", "PostToolUseFailure", "PermissionDenied"}
CODEX_ACTIVE = {"function_call", "custom_tool_call", "local_shell_call", "function_call_output", "custom_tool_call_output",
                "item_completed", "exec_command_end", "patch_apply_end", "mcp_tool_call_end", "web_search_end", "agent_message"}
WINDOWS = {300: "five_hour", 10080: "seven_day"}
WINDOW_TEXT = {"five_hour": "agents.5_hours", "seven_day": "agents.7_days", "seven_day_opus": "agents.7_days_opus", "seven_day_sonnet": "agents.7_days_sonnet"}
TEXTS = {"approval": "agents.asking_for_permission", "waiting": "agents.waiting_for_your_answer", "error": "agents.error", "working": "agents.working",
         "done": "agents.finished", "idle": "agents.idle", "ended": "agents.session_ended"}


def _private(req):
    # Diffs, sub-agent conversations and git state stay off view-only screens and off devices the owner never added.
    if req.get("see", req.get("role")) == "view":
        raise web.HTTPForbidden()


def _without_commands(session):
    out = {**session}
    if out.get("calls"):
        out["calls"] = [{**call, "text": ""} for call in out["calls"]]
    if out["status"] == "working" or (out["status"] == "approval" and not out.get("approvals")):
        out["detail"] = ""
    if out.get("log"):
        out["log"] = [{**{k: v for k, v in e.items() if k != "head"}, "text": e.get("head", e["text"])} for e in out["log"]]
    if out.get("subagents"):
        out["subagents"] = {sid: {**sub, **({"calls": [{**call, "text": ""} for call in sub["calls"]]} if sub.get("calls") else {}),
                                  **({"detail": ""} if sub["status"] == "working" else {})} for sid, sub in out["subagents"].items()}
    return out


def project_of(cwd):
    return os.path.basename(str(cwd or "").rstrip("\\/")) or "Session"


def stamp_of(text):
    try:
        return datetime.fromisoformat(str(text).replace("Z", "+00:00")).timestamp()
    except ValueError:
        return float("-inf")


def what(event):
    tool = str(event.get("tool_name") or "")
    return tools.line(tool, event.get("tool_input"), event.get("cwd")) or tool[:90]


def _activity_patch(payload):
    """Count only applied Codex patches; a proposed tool call is not a file change."""
    changes = payload.get("changes")
    if payload.get("success") is not True or not isinstance(changes, dict) or not changes:
        return None
    added = removed = files = 0
    remaining = 120_000
    for i, change in enumerate(changes.values()):
        if i >= 200:
            break
        if not isinstance(change, dict) or change.get("type") not in ("add", "delete", "update"):
            continue
        files += 1
        kind = change["type"]
        text = change.get("unified_diff" if kind == "update" else "content")
        if not isinstance(text, str) or len(text) > remaining:
            continue
        remaining -= len(text)
        if kind == "add":
            added += len(text.splitlines())
        elif kind == "delete":
            removed += len(text.splitlines())
        elif kind == "update":
            hunk = False
            for line in text.splitlines():
                if line.startswith("@@"):
                    hunk = True
                elif hunk:
                    added += line.startswith("+")
                    removed += line.startswith("-")
    return {"edits": files, "added": added, "removed": removed} if files else None


def _activity_hunks(result):
    patch = result.get("structuredPatch") if isinstance(result, dict) else None
    if not isinstance(patch, list) or not patch:
        return None
    added = removed = 0
    remaining = 120_000
    for hunk in patch[:200]:
        lines = hunk.get("lines") if isinstance(hunk, dict) else None
        if not isinstance(lines, list):
            continue
        for line in lines:
            if not isinstance(line, str):
                continue
            remaining -= len(line) + 1
            if remaining < 0:
                return {"edits": 1, "added": added, "removed": removed}
            added += line.startswith("+")
            removed += line.startswith("-")
    return {"edits": 1, "added": added, "removed": removed}


class Agents(Plugin):
    id = "agents"
    name = "agents.ai_agents"
    icon = "bot"
    description = "agents.live_sessions_permission_requests_and_usage"
    interval = 5
    always = True
    settings = [
        field("notify_approval", "agents.alert_me_when_a_session_needs", kind="bool", default=True, quick=True),
        field("notify_done", "agents.alert_me_when_a_session_finishes", kind="bool", default=True, quick=True),
        field("free_answer", "agents.offer_a_free_answer", kind="bool", default=True, help="agents.free_answer_hint"),
        field("codex", "agents.read_codex_sessions", kind="bool", default=True),
        field("account_usage", "agents.read_account_usage_with_sign_in", kind="bool", default=True,
              help="agents.account_usage_hint"),
        field("alert_claude", "agents.claude_quota_alerts", default="20, 10", help="agents.quota_alerts_hint"),
        field("alert_claude_windows", "agents.claude_alert_on", kind="select", default="all", choices=QUOTA_WINDOWS),
        field("alert_resets", "agents.alert_resets", default="48, 12", help="agents.alert_resets_hint"),
        field("alert_codex", "agents.codex_quota_alerts", default="20, 10", help="agents.quota_alerts_hint"),
        field("alert_codex_windows", "agents.codex_alert_on", kind="select", default="all", choices=QUOTA_WINDOWS),
    ]
    widgets = [
        dict(type="agents.sessions", may=[], label="agents.ai_agent_sessions", icon="bot", w=6, h=4, fields=[
            field("only", "agents.sessions_shown", kind="select", default="all",
                  choices=[["all", "agents.all_agents"], *[[agent, name] for agent, name in NAMES.items()]]),
            field("expand", "agents.open_details_on_tap", kind="bool", default=True),
        ]),
        dict(type="agents.usage", may=[], label="agents.ai_agent_usage", icon="battery", w=4, h=4, fields=[]),
    ]

    async def start(self):
        self.sessions = {}
        self.pending = {}
        self.resolved = {}
        self.diffs = OrderedDict()
        self.files = {}
        self.codex_usage = (0, None)
        self.codex_resets = []
        self.codex_lock = asyncio.Lock()
        self.codex_read_at, self.codex_task = 0, None
        self.codex_parents = {}
        self.briefs = {}
        self.transcripts = {}
        self.scans, self.scanning = {}, set()
        self.sub_files = {}
        self.codex_titles = (0, {})
        self.codex_firsts = {}
        self.gemini_chats = {}
        self.store = self.data_dir / "agents.usage.json"
        self.claude_usage = read_json(self.store, {})
        self.claude_version = ""
        self.gemini_usage = {}
        self.account_next, self.account_task = {}, None
        self.quota_seen, self.started, self.session_files, self.reset_seen = {}, time.time(), {}, set()
        self.hooked = set()
        asyncio.get_running_loop().run_in_executor(None, self._refresh_hooks)

    def _refresh_hooks(self):
        if os.environ.get("VITRUVIAN_HUB_AUTO_HOOKS") != "1":
            return
        try:
            refresh(self.host.settings["port"])
        except Exception as error:
            print(f"agents: hooks: {error!r}", flush=True)

    async def stop(self):
        self.defer_pending_approvals()

    def defer_pending_approvals(self):
        approvals = getattr(self, "pending", None)
        if approvals is None:
            return
        for pending in approvals.values():
            if not pending["answer"].done():
                pending["answer"].set_result(None)
        approvals.clear()

    def _settle(self, key, thread=None, done=None, outcome="elsewhere", prompt=None, same=True, before=float("inf")):
        for pending in self.pending.values():
            asked = pending["event"]
            if pending["key"] != key or pending["answer"].done() or pending["at"] > before:
                continue
            if thread is not None and str(asked.get("agent_id") or "") != thread:
                continue
            # Async hooks can arrive late: a prompt only settles requests from other prompts, a stop only its own.
            if prompt and asked.get("prompt_id") and (asked["prompt_id"] == prompt) != same:
                continue
            if done and (asked.get("tool_name"), asked.get("tool_input")) != (done.get("tool_name"), done.get("tool_input")):
                continue
            pending["outcome"] = outcome
            pending["answer"].set_result(None)

    def status(self):
        if self.error:
            return self.t("agents.error_error", error=self.error)
        if not self.hooked:
            return self.t("agents.no_signal_from_any_agent_yet")
        return self.t("agents.connected_names", names=", ".join(NAMES[a] for a in AGENTS if a in self.hooked))

    hook_agents = AGENTS
    hook_status = staticmethod(hook_status)
    change_hooks = staticmethod(change_hooks)

    def routes(self):
        return [("POST", "statusline", self.claude_statusline), ("POST", "decide", self.decide),
                ("GET", "diff", self.diff), ("GET", "subagent", self.subagent), ("GET", "conversation", self.conversation), ("POST", "dismiss", self.dismiss),
                ("GET", "git", self.git),
                ("GET", "codex-limits", self.codex_limits), ("POST", "codex-reset", self.codex_reset),
                *[("POST", agent, self.agent_hook) for agent in AGENTS],
                *[("POST", f"{agent}-approval", self.approval_hook) for agent in APPROVERS]]


    def _set(self, session, status, detail="", quiet=False):
        if (session["status"], session["detail"]) == (status, detail):
            return
        previous = session["status"]
        if status != "waiting":
            session.pop("choices", None)
        session.update(status=status, detail=detail, since=time.time())
        head = self.t(TEXTS[status])
        self._log(session, {"text": head + (f": {detail}" if detail else ""), "status": status,
                            **({"head": head} if detail and status in ("working", "approval") else {})})
        if quiet or previous == status:
            return
        who, where = NAMES[session["agent"]], session["project"]
        target = {"agent": session["agent"], "id": session["id"]}
        if status == "approval" and self.config.get("notify_approval", True):
            self.notify(self.t("agents.who_is_waiting_for_permission", who=who), f"{where}: {detail}" if detail else where, who, sticky=True,
                        until="agents.attention", open=target, kind="attention", safe=where)
        elif status == "waiting" and self.config.get("notify_approval", True):
            self.notify(self.t("agents.who_is_waiting_for_your_answer", who=who), where, who, sticky=True, until="agents.attention", open=target,
                        kind="attention")
        elif status == "error":
            self.notify(self.t("agents.who_stopped_on_an_error", who=who), where, who, open=target, kind="error")
        elif status == "done" and previous == "working" and self.config.get("notify_done", True):
            self.notify(self.t("agents.who_is_done", who=who), where, who, open=target, kind="done")

    @staticmethod
    def _log(session, entry):
        session["log"] = (session.get("log", []) + [{"t": round(time.time()), **entry}])[-40:]

    def _edit(self, session, file, lines, by=None):
        added, removed, text, cut = edits.summary(lines)
        name = os.path.basename(file.replace("\\", "/").rstrip("/")) or file
        diff_id = uuid.uuid4().hex[:16]
        self.diffs[diff_id] = {"file": file, "diff": text, "truncated": cut}
        while len(self.diffs) > MAX_DIFFS:
            self.diffs.popitem(last=False)
        session.update(detail=f"{name} +{added} −{removed}", since=time.time())
        self._log(session, {"status": "edit", "text": name, "file": file[-300:], "add": added, "del": removed, "diff": diff_id,
                            **({"by": by} if by else {})})
        self._file(session, file, added, removed, diff_id)

    def _file(self, session, file, added, removed, diff_id, net=False):
        files = session.setdefault("files", {})
        key = file[-300:]
        old = files.pop(key, None) or {"add": 0, "del": 0, "n": 0}
        files[key] = {"name": os.path.basename(key.replace("\\", "/").rstrip("/")) or key, "diff": diff_id, "t": round(time.time()),
                      "add": added if net else old["add"] + added, "del": removed if net else old["del"] + removed,
                      "n": old["n"] + 1, **({"net": True} if net else {})}
        while len(files) > 200:
            self.diffs.pop(files.pop(next(iter(files)))["diff"], None)

    @staticmethod
    def _call(target, call_id, text, state):
        """Remember the last tool calls of a session or subagent, linked by call id."""
        if not text:
            return
        calls = target.setdefault("calls", [])
        found = next((c for c in reversed(calls) if c["id"] == call_id and (call_id or c["state"] == "running")), None)
        if found:
            found["state"] = state
        elif state == "running":
            calls.append({"id": call_id, "text": text[:120], "state": state})
            del calls[:-5]

    @staticmethod
    def _activity(target):
        calls = target.get("calls") or []
        running = [c for c in calls if c["state"] == "running"]
        return (running or calls or [{"text": ""}])[-1]["text"][:90]

    def _sub(self, session, sub_id, kind, name="", prompt=""):
        subs = session.setdefault("subagents", {})
        sub = subs.get(sub_id)
        if sub is None:
            sub = subs[sub_id] = {"type": kind or "Agent", "name": name, "status": "working", "detail": "", "since": time.time()}
            self._log(session, {"status": "sub", "text": self.t("agents.subagent_started_name", name=name or sub["type"])})
            for old in sorted((k for k, v in subs.items() if v["status"] != "working"), key=lambda k: subs[k]["since"])[:max(0, len(subs) - 12)]:
                del subs[old]
        if prompt and not sub.get("prompt"):
            sub["prompt"] = " ".join(str(prompt).split())[:300]
        return sub

    def _sub_done(self, session, sub, message="", status="done"):
        if sub["status"] in ("done", "unknown"):
            return
        first = next((line.strip() for line in str(message or "").splitlines() if line.strip()), "")
        sub.update(status=status, since=time.time())
        if status == "done":
            sub["detail"] = first[:160]
            for call in sub.get("calls", []):
                if call["state"] == "running":
                    call["state"] = "done"
            self._log(session, {"status": "sub", "text": self.t("agents.subagent_done_name", name=sub["name"] or sub["type"])})

    def _stale_subs(self, s, now):
        """A subagent still marked working while it and its session are silent becomes unknown instead of hanging."""
        quiet = s["status"] in ("done", "ended", "idle", "error") or now - s.get("seen", s["since"]) > SILENT
        for sub in s.get("subagents", {}).values():
            if sub["status"] == "working" and now - sub["since"] > SILENT and quiet:
                self._sub_done(s, sub, status="unknown")

    def _scan(self, key):
        path = self.transcripts.get(key)
        if path and key[0] == "claude" and key not in self.scanning:
            self.scanning.add(key)
            asyncio.get_running_loop().create_task(self._scan_task(key, path))

    async def _scan_task(self, key, path):
        try:
            state = await asyncio.to_thread(conversation.scan, path, self.scans.get(path))
        except (OSError, ValueError):
            state = None
        finally:
            self.scanning.discard(key)
        s = self.sessions.get(key)
        if not state or not s:
            return
        self.scans[path] = state
        title = state.get("custom") or s.get("pname") or conversation.title_of(state)
        tokens = conversation.context(state.get("usage"), state.get("model"), s.get("window"))
        cost, relay = state.get("cost"), state.get("relay")
        changed = (title and title != s.get("title")) or (tokens and tokens != s.get("tokens")) or (
            cost and cost != s.get("cost")) or (relay and relay != s.get("relay"))
        if title:
            s["title"] = title
        if tokens:
            s["tokens"] = tokens
        if cost:
            s["cost"] = cost
        if relay:
            s["relay"] = relay
        if changed:
            self._emit()

    def _claude_sub(self, s, e, name):
        sub_id = e.get("agent_id")
        key = (s["agent"], s["id"])
        if not isinstance(sub_id, str) or not sub_id:
            args = e.get("tool_input")
            if name == "PreToolUse" and e.get("tool_name") in ("Agent", "Task") and isinstance(args, dict):
                self.briefs.setdefault(key, []).append((str(args.get("subagent_type") or ""), str(args.get("description") or "")[:120],
                                                        str(args.get("prompt") or "")[:300]))
                del self.briefs[key][:-8]
            return None
        kind = str(e.get("agent_type") or "")[:60]
        name_of, prompt = str(e.get("agent_name") or "")[:120], str(e.get("prompt") or "")
        if sub_id not in s.get("subagents", {}):
            briefs = self.briefs.get(key, [])
            brief = next((b for b in briefs if b[0] in (kind, "")), None)
            if brief:
                briefs.remove(brief)
                name_of, prompt = brief[1], brief[2]
        sub = self._sub(s, sub_id[:80], kind, name_of, prompt)
        sub["since"] = time.time()
        file = e.get("agent_transcript_path")
        if not (isinstance(file, str) and file.endswith(".jsonl")) and key in self.transcripts:
            file = os.path.join(self.transcripts[key][:-6], "subagents", f"agent-{sub_id.removeprefix('agent-')}.jsonl")
        if isinstance(file, str) and file.endswith(".jsonl") and (sub.get("conv") or conversation.readable(file)):
            self.sub_files[(*key, sub_id[:80])] = file
            sub["conv"] = True
        if name == "SubagentStop":
            self._sub_done(s, sub, e.get("last_assistant_message"))
        elif e.get("tool_name") and name in ("PreToolUse", "PostToolUse", "PostToolUseFailure"):
            sub["status"] = "working"
            state = {"PreToolUse": "running", "PostToolUse": "done"}.get(name, "error")
            self._call(sub, str(e.get("tool_use_id") or ""), what(e), state)
            sub["detail"] = self._activity(sub)
        return sub

    async def dismiss(self, req):
        origin = req.headers.get("Origin")
        if origin and origin != f"http://{req.host}":
            raise web.HTTPForbidden()
        try:
            body = await req.json()
            key = (body["agent"], body["id"])
            if not all(isinstance(part, str) for part in key):
                raise ValueError()
        except (ValueError, KeyError, TypeError):
            raise web.HTTPBadRequest()
        for pending in self.pending.values():
            if pending["key"] == key and not pending["answer"].done():
                pending["answer"].set_result(None)
        gone = self.sessions.pop(key, None)
        for sub_key in [k for k in self.sub_files if k[:2] == key]:
            del self.sub_files[sub_key]
        for entry in (gone or {}).get("log", []):
            self.diffs.pop(entry.get("diff"), None)
        self._emit()
        return web.json_response({"ok": bool(gone)})


    async def _codex_read(self):
        self.codex_read_at = time.time()
        result = await codex_app.call("account/rateLimits/read")
        limits = result.get("rateLimits") or {}
        credits = limits.get("credits") or {}
        self._codex_limits({
            "plan_type": limits.get("planType"),
            "credits": {"has_credits": credits.get("hasCredits"), "unlimited": credits.get("unlimited"), "balance": credits.get("balance")},
            **{slot: {"used_percent": w["usedPercent"], "window_minutes": w.get("windowDurationMins"), "resets_at": w.get("resetsAt")}
               for slot in ("primary", "secondary") if isinstance(w := limits.get(slot), dict)},
        }, time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime()))
        summary = result.get("rateLimitResetCredits") or {}
        self.codex_resets = [
            {"id": c["id"], "title": c.get("title"), "expires": c.get("expiresAt"), "granted": c.get("grantedAt")}
            for c in summary.get("credits") or [] if c.get("status") == "available" and isinstance(c.get("id"), str)
        ]
        self._emit()

    async def codex_limits(self, req):
        async with self.codex_lock:
            try:
                await self._codex_read()
            except (OSError, RuntimeError, ValueError, asyncio.TimeoutError) as error:
                return web.json_response({"error": str(error)[:200]}, status=502)
        return web.json_response({"resets": self.codex_resets})

    async def codex_reset(self, req):
        origin = req.headers.get("Origin")
        if req.content_type != "application/json" or (origin and origin != f"http://{req.host}"):
            raise web.HTTPForbidden()
        try:
            credit = (await req.json())["credit"]
            if not isinstance(credit, str) or credit not in {c["id"] for c in self.codex_resets}:
                raise ValueError()
        except (ValueError, KeyError, TypeError):
            raise web.HTTPBadRequest()
        async with self.codex_lock:
            try:
                result = await codex_app.call("account/rateLimitResetCredit/consume",
                                              {"idempotencyKey": str(uuid.uuid4()), "creditId": credit})
                outcome = (result or {}).get("outcome") or "unknown"
                await self._codex_read()
            except (OSError, RuntimeError, ValueError, asyncio.TimeoutError) as error:
                return web.json_response({"error": str(error)[:200]}, status=502)
        return web.json_response({"outcome": outcome, "resets": self.codex_resets})

    async def subagent(self, req):
        _private(req)
        if req.get("commands") is False:
            raise web.HTTPForbidden()
        q = req.query
        key = (q.get("agent", ""), q.get("id", ""))
        path = self.sub_files.get((*key, q.get("sub", "")))
        if not path:
            raise web.HTTPNotFound()
        try:
            messages, cut = await asyncio.to_thread(conversation.read, path, self.sessions.get(key, {}).get("cwd", ""))
        except OSError:
            raise web.HTTPNotFound()
        return web.json_response({"messages": messages, "cut": cut})

    async def conversation(self, req):
        _private(req)
        if req.get("commands") is False:
            raise web.HTTPForbidden()
        key = (req.query.get("agent", ""), req.query.get("id", ""))
        session, path = self.sessions.get(key), self.transcripts.get(key)
        if not session or not (path or key[0] == "opencode"):
            raise web.HTTPNotFound()
        cwd = session.get("cwd", "")
        try:
            if key[0] == "opencode":
                found = await asyncio.to_thread(chats.opencode, key[1], cwd)
            elif key[0] == "copilot":
                found = await asyncio.to_thread(chats.copilot, path, cwd)
            elif key[0] == "gemini":
                found = await asyncio.to_thread(chats.gemini, path, cwd)
            else:
                messages, cut = await asyncio.to_thread(conversation.read, path, cwd, True)
                return web.json_response({"messages": messages, "cut": cut})
            if found is None:
                raise web.HTTPNotFound()
            messages, cut = conversation.shape(found)
        except (OSError, sqlite3.Error):
            raise web.HTTPNotFound()
        return web.json_response({"messages": messages, "cut": cut})

    async def diff(self, req):
        _private(req)
        found = self.diffs.get(req.query.get("id", ""))
        if not found:
            raise web.HTTPNotFound()
        return web.json_response(found)

    async def git(self, req):
        _private(req)
        key = (req.query.get("agent", ""), req.query.get("id", ""))
        s = self.sessions.get(key)
        if not s or not s.get("cwd") or not s.get("files"):
            raise web.HTTPNotFound()
        others = [o.get("cwd", "") for k, o in self.sessions.items() if k != key and o["status"] != "ended"]
        try:
            found = await asyncio.to_thread(git_check, s["cwd"], list(s["files"]), others)
        except (OSError, ValueError, subprocess.SubprocessError):
            found = None
        if not found:
            raise web.HTTPNotFound()
        return web.json_response(found)

    def _emit(self):
        now = time.time()
        for key, s in list(self.sessions.items()):
            if now - s["since"] > KEEP and now - s.get("seen", 0) > KEEP:
                del self.sessions[key]
                self.scans.pop(self.transcripts.pop(key, ""), None)
                self.gemini_chats.pop(key, None)
            else:
                self._stale_subs(s, now)
                if s.get("compacting") and now - s["compacting"]["at"] > 900:
                    del s["compacting"]
        approvals = {}
        for pending in self.pending.values():
            if not pending["answer"].done():
                approvals.setdefault(pending["key"], []).append(pending["public"])
        sessions = []
        for key, session in self.sessions.items():
            requests = approvals.get(key)
            if not requests and not session.get("log"):
                continue
            if requests:
                asking = requests[0].get("kind") in ("question", "plan")
                session = {**session, "status": "waiting" if asking else "approval", "detail": requests[0]["tool"],
                           "approvals": [request["id"] for request in requests]}
            sessions.append(session)
        sessions.sort(key=lambda s: (ORDER.index(s["status"]), -s["since"]))
        state = {
            "sessions": [{**s, "since": round(s["since"]), "seen": round(s.get("seen", s["since"])), "talk": (s["agent"], s["id"]) in self.transcripts or (s["agent"] == "opencode" and bool(chats.opencode_db()))}
                         for s in sessions],
            "attention": sum(s["status"] in ("approval", "waiting") for s in sessions),
            "working": sum(s["status"] == "working" for s in sessions),
        }
        for name, usage in (("claude", self.claude_usage), ("codex", self.codex_usage[1]), ("gemini", self.gemini_usage)):
            windows = {k: v for k, v in (usage or {}).items() if isinstance(v, dict) and v.get("resets_at", 0) > now}
            if windows:
                self._quota_alerts(name, windows, now)
                state[name] = {**windows, **{k: usage[k] for k in ("plan", "credits", "stale") if usage.get(k)}}
                if name == "claude" and now - usage.get("at", 0) > USAGE_FRESH:
                    state[name]["stale"] = True
        resets = [c for c in self.codex_resets if not c["expires"] or c["expires"] > now]
        if resets:
            state.setdefault("codex", {})["resets"] = resets
        banked = [c for c in self.claude_usage.get("resets") or [] if not c["expires"] or c["expires"] > now]
        if banked:
            state.setdefault("claude", {})["resets"] = banked
        for name, found in (("claude", banked), ("codex", resets)):
            self._reset_alert(name, found, now)
        self.publish({r["id"]: r for requests in approvals.values() for r in requests}, part="approvals")
        self.resolved = {rid: r for rid, r in self.resolved.items() if now - r["at"] < RESOLVED_KEEP}
        self.publish(dict(self.resolved), part="resolved")
        self.publish(state)

    def redact(self, key, value):
        # View-only screens see that a request waits and until when, never the command, the paths, the plan or the answers.
        if key == "agents_approvals":
            return {rid: {**{k: r[k] for k in PUBLIC_FIELDS if k in r}, "detail": "", "cwd": "", "redacted": True,
                          "options": [{"id": o["id"], "label": o["label"]} for o in r.get("options", [])]}
                    for rid, r in value.items()}
        if key == "agents":
            return {**value, "sessions": [{**{k: v for k, v in session.items() if k not in PRIVATE_SESSION}, "private": True}
                                          for session in value.get("sessions", [])]}
        return value

    def hide_commands(self, key, value):
        if key != "agents" or not isinstance(value, dict):
            return value
        return {**value, "sessions": [_without_commands(session) for session in value.get("sessions", [])]}

    async def approval_hook(self, req):
        if req.remote not in LOCAL or req.headers.get("Origin"):
            raise web.HTTPForbidden()
        if req.content_type != "application/json":
            raise web.HTTPUnsupportedMediaType()
        try:
            event = await req.json()
        except ValueError:
            raise web.HTTPBadRequest()
        if not isinstance(event, dict) or event.get("hook_event_name") != "PermissionRequest":
            raise web.HTTPBadRequest()
        agent = req.match_info["name"].split("-")[0]
        sid = event.get("session_id")
        if not isinstance(sid, str) or not sid or len(sid) > 200:
            raise web.HTTPBadRequest()
        if agent == "codex" and not self.config.get("codex", True):
            return web.json_response({})
        self.hooked.add(agent)
        kind = approvals.kind_of(agent, event)
        info = ("", "") if kind else approvals.describe(agent, event)
        if not info or len(self.pending) >= 30:
            self._event(agent, event)
            return web.json_response({})
        tool, detail = info
        key = (agent, sid)
        session = self._session(agent, sid)
        cwd = str(event.get("cwd") or "")[:2048]
        if cwd and session["project"] == "Session":
            session["project"] = project_of(cwd)
        extra = {}
        if kind == "question":
            extra["questions"] = approvals.questions(event)
            extra["other"] = bool(self.config.get("free_answer", True))
            tool, detail = self.t("agents.question"), extra["questions"][0]["question"]
            options, decisions = approvals.question_choices()
        elif kind == "plan":
            tool, extra["plan"] = self.t("agents.plan_ready"), event["tool_input"]["plan"][:20000]
            options, decisions = approvals.plan_choices(event)
        else:
            options, decisions = approvals.choices(agent, event)
        self._set(session, "waiting" if kind else "approval", tool, quiet=True)
        request_id = uuid.uuid4().hex
        answer = asyncio.get_running_loop().create_future()
        pending = {
            "key": key, "answer": answer, "decisions": decisions, "transport": req.transport, "event": event, "agent": agent,
            "at": time.time(),
            "expires": time.monotonic() + (ASK_TIMEOUT if kind else APPROVAL_TIMEOUT),
            "public": {"id": request_id, "kind": kind or "permission", "tool": tool, "detail": detail, "cwd": cwd,
                       "app": NAMES[agent], "project": session["project"], "options": options,
                       "since": round(time.time()), "expires": round(time.time() + (ASK_TIMEOUT if kind else APPROVAL_TIMEOUT)), **extra},
        }
        self.pending[request_id] = pending
        outcome = "disconnected"
        try:
            self._emit()
            if self.config.get("notify_approval", True):
                title = "agents.who_is_waiting_for_your_answer" if kind else "agents.who_is_waiting_for_permission"
                self.notify(self.t(title, who=NAMES[agent]), f"{session['project']} · {tool}",
                            NAMES[agent], sticky=True, approval_id=request_id, open={"agent": agent, "id": sid}, kind="attention")
            while not answer.done():
                remaining = pending["expires"] - time.monotonic()
                if remaining <= 0 or not req.transport or req.transport.is_closing():
                    # Never a default yes: an empty reply sends the request back to the agent's own dialog.
                    outcome = "disconnected" if not req.transport or req.transport.is_closing() else "expired"
                    return web.json_response({})
                await asyncio.wait({answer}, timeout=min(remaining, 1))
            decision = answer.result()
            outcome = pending.get("outcome") or ("answered" if decision else "deferred")
            return web.json_response({"hookSpecificOutput": {
                "hookEventName": "PermissionRequest", "decision": decision,
            }} if decision else {})
        finally:
            self.resolved[request_id] = {"state": outcome, "at": time.time(), "app": NAMES[agent]}
            if self.pending.pop(request_id, None) is pending:
                s = self.sessions.get(key)
                # A hook killed by the agent means its dialog was denied or interrupted, and no later hook says so.
                if outcome == "disconnected" and s and s["status"] in ("approval", "waiting") and all(
                        p["key"] != key for p in self.pending.values()):
                    self._set(s, "idle", quiet=True)
                self._emit()

    async def decide(self, req):
        if req.content_type != "application/json":
            raise web.HTTPUnsupportedMediaType()
        origin = req.headers.get("Origin")
        if origin and origin != f"http://{req.host}":
            raise web.HTTPForbidden()
        try:
            body = await req.json()
            request_id, choice = body["id"], body["choice"]
            if not isinstance(request_id, str) or not isinstance(choice, str):
                raise ValueError()
        except (ValueError, KeyError, TypeError):
            raise web.HTTPBadRequest(text=self.t("agents.invalid_answer"))
        pending = self.pending.get(request_id)
        if not pending or pending["answer"].done() or time.monotonic() >= pending["expires"] or (
            pending["transport"] is None or pending["transport"].is_closing()
        ):
            raise web.HTTPConflict(text=self.t("agents.this_request_is_no_longer_pending"))
        kind = pending["public"]["kind"]
        if kind == "question" and choice == "answer":
            try:
                decision = approvals.answer(pending["agent"], pending["event"], pending["public"]["questions"], body.get("answers"))
            except ValueError:
                raise web.HTTPBadRequest(text=self.t("agents.invalid_answer"))
        elif choice in pending["decisions"]:
            decision = pending["decisions"][choice]
            if kind == "plan" and choice == "changes":
                message = body.get("message")
                if not isinstance(message, str) or not message.strip():
                    raise web.HTTPBadRequest(text=self.t("agents.say_what_to_change"))
                decision = {**decision, "message": message.strip()[:4000]}
        else:
            raise web.HTTPBadRequest(text=self.t("agents.this_option_isnt_available"))
        pending["answer"].set_result(decision)
        session = self.sessions.get(pending["key"])
        if session and session["status"] in ("approval", "waiting") and choice != "defer":
            self._set(session, "working", quiet=True)
        self._emit()
        return web.json_response({"ok": True})

    def _session(self, agent, sid):
        return self.sessions.setdefault((agent, sid), {
            "id": sid, "agent": agent, "project": "Session", "status": "idle", "detail": "", "since": time.time(),
        })


    def _activity_marker(self, kind, session, event_id, at=None, **counts):
        observe = getattr(self.host, "activity_agent_marker", None)
        if not observe or not isinstance(event_id, str) or not event_id:
            return
        now = time.time()
        at = now if at is None else at
        if not math.isfinite(at) or at > now + 1:
            return
        try:
            observe(kind, session["agent"], session["id"], session["project"], event_id, min(at, now), **counts)
        except Exception:
            # Analytics must never disrupt a permission prompt or the Agents widgets.
            return

    async def agent_hook(self, req):
        if req.remote not in LOCAL or req.headers.get("Origin"):
            raise web.HTTPForbidden()
        try:
            event = await req.json()
        except ValueError:
            raise web.HTTPBadRequest()
        if not isinstance(event, dict):
            raise web.HTTPBadRequest()
        agent = req.match_info["name"]
        self.hooked.add(agent)
        self._event(agent, event)
        return web.json_response({"ok": True})

    def _event(self, agent, e):
        sid, name = e.get("session_id"), e.get("hook_event_name")
        if not isinstance(sid, str) or not sid or len(sid) > 2048 or not name:
            return
        if str(e.get("entrypoint") or "").startswith("sdk"):
            return
        key = (agent, sid)
        if name == "SessionEnd":
            self._settle(key, outcome="disconnected")
            ended = self.sessions.get(key)
            self.briefs.pop(key, None)
            if ended and ended.get("log"):
                for sub in ended.get("subagents", {}).values():
                    self._sub_done(ended, sub, status="unknown")
                self._set(ended, "ended", quiet=True)
            else:
                self.sessions.pop(key, None)
            return self._emit()
        if name in TURN_EVENTS or name in TOOL_DONE:
            self._settle(key, str(e.get("agent_id") or ""), e if name in TOOL_DONE else None, prompt=e.get("prompt_id"),
                         same=name != "UserPromptSubmit")
        s = self._session(agent, sid)
        s["seen"] = time.time()
        if name in ("Stop", "StopFailure", "UserPromptSubmit") or (agent == "gemini" and name in ("PreToolUse", "PostToolUse")):
            s.pop("compacting", None)
        if isinstance(e.get("cwd"), str) and e["cwd"] and not e.get("agent_id"):
            s["cwd"] = e["cwd"][:2048]
            if s["project"] == "Session":
                s["project"] = project_of(e["cwd"])
        path = e.get("transcript_path")
        if isinstance(path, str) and path.endswith((".jsonl", ".json")) and len(path) < 1024:
            self.transcripts[key] = path
        self._scan(key)
        if name in ("SessionUpdate", "SessionDiff"):
            return self._update(s, e)
        sub = self._claude_sub(s, e, name)
        if name in ("SubagentStart", "SubagentStop"):
            return self._emit()
        status = CLAUDE_EVENTS.get(name)
        detail = ""
        if name == "PermissionRequest":
            detail = what(e)
        elif name in ("PreToolUse", "PostToolUse", "PostToolUseFailure"):
            if name == "PostToolUse" and str(e.get("tool_name") or "").endswith("ccd_turn__wrap_up") and not sub:
                # The app shows this question after the turn stops, so Stop turns it into a wait.
                s["ask"] = approvals.end_of_turn(e.get("tool_input"))
            if sub:
                detail = f"{sub['name'] or sub['type']}: {sub['detail']}"[:90]
            else:
                state = {"PreToolUse": "running", "PostToolUse": "done"}.get(name, "error")
                self._call(s, str(e.get("tool_use_id") or ""), what(e), state)
                detail = self._activity(s)
        elif name == "Notification":
            kind = e.get("notification_type")
            if kind in ("permission_prompt", "ToolPermission"):
                status, detail = "approval", s["detail"] if s["status"] == "approval" else str(e.get("message") or "")[:90]
            elif kind in ("agent_needs_input", "elicitation_dialog"):
                status = "waiting"
            elif kind == "idle_prompt" and s["status"] == "working":
                status = "waiting"
        elif name == "PreCompact":
            s["compacting"] = {"trigger": str(e.get("trigger") or "auto")[:12], "at": time.time()}
            detail = self.t("agents.compacting")
        elif name == "PostCompact":
            s.pop("compacting", None)
        elif name == "UserPromptSubmit":
            s.pop("ask", None)
        elif name == "Stop" and s.get("ask"):
            asked = s.pop("ask")
            status, detail, s["choices"] = "waiting", asked["text"], asked["choices"]
        changes = edits.from_tool(e.get("tool_input"), e.get("tool_response")) if name == "PostToolUse" else []
        if status and not changes:
            self._set(s, status, detail)
        for file, lines in changes:
            s["status"] = "working"
            self._edit(s, file, lines, by=sub and (sub["name"] or sub["type"]))
        if status or changes:
            self._emit()
        if getattr(self.host, "activity_agent_marker", None):
            if name == "UserPromptSubmit" and not sub:
                self._activity_marker("task", s, e.get("prompt_id"))
            if name == "PostToolUse" and changes:
                counts = _activity_hunks(e.get("tool_response"))
                tool = str(e.get("tool_name") or "").lower()
                if counts is None and agent == "claude" and tools.ALIASES.get(tool) in ("Edit", "MultiEdit", "Write"):
                    counts = {"edits": len(changes)}
                if counts:
                    self._activity_marker("edit", s, e.get("tool_use_id"), **counts)

    def _update(self, s, e):
        """Title, tokens and net file changes sent by the OpenCode bridge."""
        if isinstance(e.get("title"), str) and e["title"].strip():
            s["title"] = e["title"].strip()[:120]
        tokens = e.get("tokens") if isinstance(e.get("tokens"), dict) else None
        if tokens:
            cache = tokens.get("cache") if isinstance(tokens.get("cache"), dict) else {}
            s["tokens"] = conversation.context({"input_tokens": tokens.get("input"), "cache_read_input_tokens": cache.get("read"),
                                                "cache_creation_input_tokens": cache.get("write")}, str(e.get("model") or ""))
        if isinstance(e.get("cost"), (int, float)):
            s["cost"] = round(float(e["cost"]), 4)
        for change in (e.get("files") if isinstance(e.get("files"), list) else [])[:200]:
            if not isinstance(change, dict) or not isinstance(change.get("file"), str):
                continue
            text = next((change[k] for k in ("unifiedDiff", "diff", "patch") if isinstance(change.get(k), str)), "")
            lines = text.splitlines()
            lines = lines[next((i for i, x in enumerate(lines) if x.startswith("@@")), len(lines)):]
            added, removed, body, cut = edits.summary(lines)
            diff_id = uuid.uuid4().hex[:16]
            self.diffs[diff_id] = {"file": change["file"], "diff": body, "truncated": cut}
            self._file(s, change["file"], int(change.get("additions") or added), int(change.get("deletions") or removed), diff_id, net=True)
        while len(self.diffs) > MAX_DIFFS:
            self.diffs.popitem(last=False)
        self._emit()

    async def claude_statusline(self, req):
        if req.remote not in LOCAL:
            raise web.HTTPForbidden()
        try:
            body = await req.json()
            limits = body.get("rate_limits") or {}
        except (ValueError, AttributeError):
            raise web.HTTPBadRequest()
        if isinstance(body.get("version"), str):
            self.claude_version = body["version"][:20]
        s = self.sessions.get(("claude", str(body.get("session_id") or "")))
        window = body.get("context_window") if isinstance(body.get("context_window"), dict) else {}
        cost = body.get("cost") if isinstance(body.get("cost"), dict) else {}
        if s and isinstance(window.get("context_window_size"), int):
            s["window"] = window["context_window_size"]
            state = self.scans.get(self.transcripts.get(("claude", s["id"])), {})
            s["tokens"] = conversation.context(state.get("usage"), state.get("model"), s["window"]) or s.get("tokens")
        if s and isinstance(cost.get("total_cost_usd"), (int, float)):
            s["cost"] = round(float(cost["total_cost_usd"]), 4)
        usage = {}
        for window, w in (limits.items() if isinstance(limits, dict) else ()):
            if isinstance(w, dict) and "used_percentage" in w and w.get("resets_at"):
                usage[window] = {"pct": round(float(w["used_percentage"])), "resets_at": int(w.get("resets_at") or 0)}
        if usage:
            self.claude_usage = {**self.claude_usage, **usage, "stale": False, "at": int(time.time())}
            write_json(self.store, self.claude_usage)
            self._emit()
        return web.json_response({"ok": True})


    def _codex(self):
        home = os.environ.get("CODEX_HOME") or os.path.expanduser("~/.codex")
        now = time.time()
        paths = glob.glob(os.path.join(home, "sessions", "*", "*", "*", "rollout-*.jsonl"))
        if self.codex_usage[1] is None and paths:
            for path in sorted(paths, key=lambda p: os.path.getmtime(p) if os.path.exists(p) else 0)[-6:]:
                self._codex_last_limits(path)
        for path in paths:
            try:
                mtime, size = os.path.getmtime(path), os.path.getsize(path)
            except OSError:
                continue
            if now - mtime > 12 * 3600:
                continue
            first = path not in self.files
            offset = self.files.get(path, max(0, size - 400_000))
            if size < offset:
                offset = 0
            if size == offset:
                continue
            with open(path, "rb") as f:
                f.seek(offset)
                chunk = f.read()
            end = chunk.rfind(b"\n") + 1
            self.files[path] = offset + end
            lines = chunk[:end].split(b"\n")
            if first and offset:
                lines = lines[1:]
            filename = os.path.basename(path).removesuffix(".jsonl")
            match = CODEX_ID.search(filename)
            key = ("codex", match.group().lower() if match else filename)
            parent = self._codex_parent(path)
            sub = None
            if parent:
                key = ("codex", parent["id"])
            else:
                self.transcripts[key] = path
            s = self.sessions.get(key) or {"id": key[1], "agent": "codex", "project": "Codex", "status": "idle", "detail": "", "since": mtime}
            if parent:
                sub = self._sub(s, filename[-36:], parent["type"], parent["name"])
                sub["conv"] = True
                self.sub_files[(*key, filename[-36:])] = path
            seen = False
            for raw in lines:
                if not raw.strip():
                    continue
                try:
                    o = json.loads(raw)
                except ValueError:
                    continue
                payload = o.get("payload") if isinstance(o.get("payload"), dict) else {}
                kind = payload.get("type") or ""
                if isinstance(payload.get("cwd"), str) and payload["cwd"] and not parent:
                    s["project"], s["cwd"] = project_of(payload["cwd"]), payload["cwd"][:2048]
                target = sub or s
                if o.get("type") == "response_item" and kind in ("custom_tool_call", "function_call", "local_shell_call"):
                    patch = edits.patch_text(payload.get("input") or payload.get("arguments"))
                    for file, change in edits.from_patch(patch) if patch else []:
                        seen = True
                        self._edit(s, file, change, by=sub and (sub["name"] or sub["type"]))
                    text = tools.line(payload.get("name") or "shell", payload.get("arguments") or payload.get("input")
                                      or payload.get("action"), s.get("cwd", ""))
                    self._call(target, str(payload.get("call_id") or ""), text, "running")
                    if not parent and (str(payload.get("name") or "").startswith("request_user_input")
                                       or "tools.request_user_input" in str(payload.get("input") or "")):
                        s["asked"] = True
                elif o.get("type") == "response_item" and kind in ("function_call_output", "custom_tool_call_output"):
                    failed = conversation.codex_output(payload.get("output"))[1]
                    self._call(target, str(payload.get("call_id") or ""), "-", "error" if failed else "done")
                elif o.get("type") == "response_item" and kind == "message" and payload.get("role") == "user":
                    text = "".join(str(c.get("text", "")) for c in payload.get("content") or [] if isinstance(c, dict))
                    if text.lstrip().startswith("<subagent_notification>"):
                        self._codex_notice(s, text)
                if (kind in CODEX_ACTIVE and not parent and s["status"] in ("approval", "waiting")
                        and stamp_of(o.get("timestamp")) > s["since"]):
                    self._set(s, "working", quiet=True)
                if o.get("type") != "event_msg":
                    continue
                if getattr(self.host, "activity_agent_marker", None):
                    if kind in ("task_started", "turn_started") and not parent:
                        self._activity_marker("task", s, payload.get("turn_id"), stamp_of(o.get("timestamp")))
                    elif kind == "patch_apply_end" and (counts := _activity_patch(payload)):
                        self._activity_marker("edit", s, payload.get("call_id"), stamp_of(o.get("timestamp")), **counts)
                if kind in ("collab_agent_spawn_end", "collab_close_end") and not parent:
                    seen = True
                    self._codex_collab(s, kind, payload)
                    continue
                if kind == "token_count" and payload.get("rate_limits"):
                    self._codex_limits(payload["rate_limits"], o.get("timestamp") or "")
                info = payload.get("info") if kind == "token_count" and isinstance(payload.get("info"), dict) else {}
                last = info.get("last_token_usage") if isinstance(info.get("last_token_usage"), dict) else {}
                if last.get("total_tokens") and info.get("model_context_window") and not parent:
                    size, used = int(info["model_context_window"]), int(last["total_tokens"])
                    s["tokens"] = {"used": used, "size": size, "pct": min(100, round(used * 100 / size))}
                if sub and kind in ("task_started", "task_complete", "turn_aborted"):
                    seen = True
                    if kind == "task_started":
                        sub.update(status="working", since=time.time())
                    else:
                        self._sub_done(s, sub, payload.get("last_agent_message"))
                    continue
                status = {"task_started": "working", "task_complete": "done", "turn_aborted": "idle"}.get(kind)
                if status:
                    self._settle(key, before=stamp_of(o.get("timestamp")))
                    asked = s.pop("asked", False)
                    if kind == "task_complete" and payload.get("error"):
                        status = "error"
                    elif kind == "task_complete" and asked:
                        status = "waiting"
                if "approval" in kind:
                    status = "approval"
                elif kind in ("error", "stream_error"):
                    status = "error"
                if status:
                    seen = True
                    detail = str(payload.get("command") or "")[:90] if status == "approval" else ""
                    self._set(s, status, detail, quiet=first)
            if sub and sub["status"] == "working":
                sub["detail"] = self._activity(sub)
            elif not sub and s["status"] == "working" and s.get("calls"):
                s["detail"] = self._activity(s)
            s["seen"] = max(s.get("seen", 0), mtime)
            if seen or key in self.sessions:
                if s["project"] == "Codex":
                    s["project"] = self._codex_project(path)
                if first:
                    s["since"] = mtime
                if not parent and key[1] not in self.codex_firsts:
                    self.codex_firsts[key[1]] = self._codex_first(path)
                self.sessions[key] = s
        titles = self._codex_names(home)
        for (agent, sid), s in self.sessions.items():
            if agent == "codex" and (titles.get(sid) or self.codex_firsts.get(sid)):
                s["title"] = titles.get(sid) or self.codex_firsts[sid]
        for (agent, _), s in self.sessions.items():
            if agent == "codex" and s["status"] == "working" and now - s["since"] > 600:
                s["status"] = "idle"

    @staticmethod
    def _codex_project(path):
        try:
            with open(path, "rb") as f:
                head = f.read(8192).decode("utf-8", "replace")
            match = re.search(r'"cwd":"((?:[^"\\]|\\.)*)"', head)
            return project_of(json.loads(f'"{match.group(1)}"')) if match else "Codex"
        except (OSError, ValueError):
            return "Codex"

    def _codex_names(self, home):
        index = os.path.join(home, "session_index.jsonl")
        try:
            mtime = os.path.getmtime(index)
        except OSError:
            return {}
        if mtime != self.codex_titles[0]:
            names = {}
            with open(index, "rb") as f:
                for raw in f:
                    try:
                        o = json.loads(raw)
                        if o.get("thread_name"):
                            names[str(o["id"]).lower()] = str(o["thread_name"])[:120]
                    except (ValueError, AttributeError, KeyError):
                        continue
            self.codex_titles = (mtime, names)
        return self.codex_titles[1]

    def _codex_parent(self, path):
        if path not in self.codex_parents:
            found = None
            try:
                with open(path, "rb") as f:
                    head = f.readline(1 << 20).decode("utf-8", "replace")
                meta = json.loads(head).get("payload") or {}
                source = meta.get("source") if isinstance(meta.get("source"), dict) else {}
                sub = source.get("subagent") if isinstance(source.get("subagent"), dict) else {}
                spawn = sub.get("thread_spawn") if isinstance(sub.get("thread_spawn"), dict) else {}
                if isinstance(spawn.get("parent_thread_id"), str):
                    found = {"id": spawn["parent_thread_id"].lower(), "type": str(spawn.get("agent_role") or "")[:60],
                             "name": str(spawn.get("agent_nickname") or "")[:120]}
            except (OSError, ValueError, AttributeError):
                pass
            self.codex_parents[path] = found
        return self.codex_parents[path]

    def _codex_last_limits(self, path):
        try:
            with open(path, "rb") as f:
                f.seek(max(0, os.path.getsize(path) - 400_000))
                tail = f.read().split(b"\n")[1:]
        except OSError:
            return
        for raw in tail:
            if b'"token_count"' in raw and b"rate_limits" in raw:
                try:
                    o = json.loads(raw)
                except ValueError:
                    continue
                self._codex_limits(o["payload"]["rate_limits"], o.get("timestamp") or "")

    def _codex_limits(self, limits, stamp):
        if stamp <= str(self.codex_usage[0]) or limits.get("limit_id") not in (None, "codex"):
            return
        credits = limits.get("credits") if isinstance(limits.get("credits"), dict) else {}
        usage = {"plan": limits.get("plan_type"),
                 "credits": credits if credits.get("has_credits") or credits.get("unlimited") else None}
        for slot in ("primary", "secondary"):
            w = limits.get(slot) or {}
            window = WINDOWS.get(w.get("window_minutes"))
            if window and "used_percent" in w:
                usage[window] = {"pct": round(float(w["used_percent"])), "resets_at": int(w.get("resets_at") or 0)}
        if any(k in usage for k in WINDOWS.values()):
            self.codex_usage = (stamp, usage)

    async def _codex_refresh(self):
        async with self.codex_lock:
            try:
                await self._codex_read()
            except (OSError, RuntimeError, ValueError, asyncio.TimeoutError):
                pass

    def _codex_first(self, path):
        try:
            with open(path, "rb") as f:
                head = []
                while f.tell() < 4 << 20 and (line := f.readline(1 << 20)):
                    head.append(line)
                    if b'"role":"user"' in line and conversation.first_user([line]):
                        break
                return conversation.first_user(head)
        except OSError:
            return None

    def _codex_collab(self, s, kind, payload):
        if kind == "collab_agent_spawn_end" and isinstance(payload.get("new_thread_id"), str):
            self._sub(s, payload["new_thread_id"].lower()[-36:], str(payload.get("new_agent_role") or "")[:60],
                      str(payload.get("new_agent_nickname") or "")[:120], payload.get("prompt") or "")
            return
        target = next((payload.get(k) for k in ("receiver_thread_id", "thread_id", "agent_id", "new_thread_id")
                       if isinstance(payload.get(k), str)), "")
        sub = s.get("subagents", {}).get(target.lower()[-36:])
        message, status = self._codex_end(payload.get("status"))
        if sub and status == "done":
            self._sub_done(s, sub, message)

    @staticmethod
    def _codex_end(status):
        """(message, status) from a Codex agent status such as {"completed": "text"} or "errored"."""
        if isinstance(status, dict) and status:
            name, value = next(iter(status.items()))
        else:
            name, value = str(status or "completed"), ""
        if name in ("running", "pending_init"):
            return "", "working"
        return (value if isinstance(value, str) else ""), "done"

    def _codex_notice(self, s, text):
        body = text.split("<subagent_notification>", 1)[1].split("</subagent_notification>", 1)[0].strip()
        try:
            notice = json.loads(body)
        except ValueError:
            return
        if not isinstance(notice, dict):
            return
        target = next((notice[k] for k in ("agent_id", "thread_id", "receiver_thread_id") if isinstance(notice.get(k), str)), "")
        sub = s.get("subagents", {}).get(target.lower()[-36:])
        message, status = self._codex_end(notice.get("status"))
        if sub and status == "done":
            self._sub_done(s, sub, message)

    def _copilot(self, s):
        workspace = sources.copilot_workspace(s["id"])
        if not workspace:
            return
        s.update({k: v for k, v in workspace.items() if v and k in ("branch", "repo")})
        if workspace["title"] or s.get("renamed"):
            s["title"] = workspace["title"] if workspace["named"] else s.get("renamed") or workspace["title"]
        if workspace["cwd"]:
            s["cwd"], s["project"] = workspace["cwd"], project_of(workspace["cwd"])
        path = str(sources.copilot_folder(s["id"]) / "events.jsonl")
        try:
            size = os.path.getsize(path)
        except OSError:
            return
        self.transcripts[("copilot", s["id"])] = path
        offset = self.files.get(path, 0)
        if size <= offset:
            return
        with open(path, "rb") as f:
            f.seek(offset)
            chunk = f.read(size - offset)
        end = chunk.rfind(b"\n") + 1
        self.files[path] = offset + end
        for raw in chunk[:end].split(b"\n"):
            if b'"tool.execution_' not in raw and b'"session.usage_checkpoint"' not in raw:
                continue
            try:
                o = json.loads(raw)
                data = o["data"]
                call_id = "copilot:" + str(data.get("toolCallId") or "")
            except (ValueError, KeyError, TypeError, AttributeError):
                continue
            if o.get("type") == "tool.execution_start" and data.get("toolName") == "rename_chat":
                s["renamed"] = conversation.first_words((data.get("arguments") or {}).get("title"), 120)
            elif o.get("type") == "tool.execution_start":
                self._call(s, call_id, tools.line(data.get("toolName"), data.get("arguments"), s.get("cwd", "")), "running")
            elif o.get("type") == "tool.execution_complete":
                self._call(s, call_id, "-", "done" if data.get("success", True) else "error")
                metrics = (data.get("toolTelemetry") or {}).get("metrics") or {}
                used, limit = metrics.get("context_current_tokens"), metrics.get("context_token_limit")
                if used and limit:
                    s["tokens"] = {"used": int(used), "size": int(limit), "pct": min(100, round(used * 100 / limit))}
            elif isinstance(data.get("totalPremiumRequests"), (int, float)):
                s["premium"] = data["totalPremiumRequests"]

    def _gemini(self, key, s):
        path = self.transcripts.get(key)
        if not path or not os.path.exists(path):
            path = sources.gemini_chat(s["id"], s.get("cwd", ""))
        if not path:
            return
        self.transcripts[key] = path
        try:
            mtime = os.path.getmtime(path)
            if self.gemini_chats.get(key) != (path, mtime):
                self.gemini_chats[key] = (path, mtime)
                s["title"] = sources.gemini_title(path) or s.get("title", "")
        except (OSError, ValueError):
            pass

    def _reset_alert(self, name, resets, now):
        """One reminder per stored reset and per lead time the user set (hours before it expires)."""
        hours = sorted({int(n) for n in re.findall(r"\d+", str(self.config.get("alert_resets", "48, 12"))) if int(n) > 0})
        for c in resets:
            if not c.get("expires"):
                continue
            left = (c["expires"] - now) / 3600
            low = next((n for n in hours if left <= n), None)
            if low is None or (name, c["id"], low) in self.reset_seen:
                continue
            self.reset_seen.update((name, c["id"], n) for n in hours if n >= low)
            self.notify(self.t("agents.reset_expires_in", who=NAMES[name], hours=max(1, math.ceil(left))), c.get("title") or "", NAMES[name])

    def _quota_alerts(self, name, windows, now):
        """One alert each time a window falls under a level the user set, then again only for a lower level."""
        levels = sorted({int(n) for n in re.findall(r"\d+", str(self.config.get(f"alert_{name}", "20, 10"))) if 0 < int(n) < 100})
        which = self.config.get(f"alert_{name}_windows", "all")
        for key, w in windows.items():
            weekly = key.startswith("seven_day")
            if not (weekly or key == "five_hour") or not isinstance(w, dict) or which not in ("all", "five_hour" if not weekly else "seven_day"):
                continue
            left = 100 - w["pct"]
            low = next((n for n in levels if left <= n), None)
            mark = (name, key, w["resets_at"])
            if low is None or self.quota_seen.get(mark, 101) <= low:
                continue
            first = mark not in self.quota_seen
            self.quota_seen[mark] = low
            if first and now - self.started < 90:
                continue
            label = self.t("agents.7_days_model", model=w["label"]) if w.get("label") else self.t(WINDOW_TEXT[key] if key in WINDOW_TEXT else "agents.7_days")
            self.notify(self.t("agents.quota_left", who=NAMES[name], left=max(0, left)), label, NAMES[name])

    def _claude_names(self):
        """Names Claude Code gives its sessions in ~/.claude/sessions/<pid>.json. A derived name (project-xx) says nothing, so it is skipped."""
        folder = Path(os.environ.get("CLAUDE_CONFIG_DIR") or Path.home() / ".claude") / "sessions"
        try:
            files = [f for f in folder.glob("*.json") if f.stat().st_mtime != self.session_files.get(f)]
        except OSError:
            return
        for file in files:
            try:
                info = json.loads(file.read_text("utf-8"))
                mtime = file.stat().st_mtime
            except (OSError, ValueError):
                continue
            s = self.sessions.get(("claude", str(info.get("sessionId") or "")))
            if s:
                self.session_files[file] = mtime
            name = info.get("name")
            if s and isinstance(name, str) and name.strip() and info.get("nameSource") not in ("derived", "default"):
                s["pname"] = s["title"] = " ".join(name.split())[:120]

    def _ponytail(self):
        changed = False
        for (agent, sid), s in self.sessions.items():
            found = ponytail.find(s["cwd"], sid) if agent == "claude" and s.get("cwd") and s["status"] != "ended" else None
            if found and found != s.get("ponytail"):
                s["ponytail"] = found
                if found["cost"] and not s.get("cost"):
                    s["cost"] = found["cost"]
                changed = True
        return changed

    async def _accounts(self):
        """Account usage read with the agents' sign-in tokens. Claude is read anyway once its status line has been silent for a while (the VS Code extension never runs it)."""
        now = time.time()
        silent = now - self.claude_usage.get("at", 0) > USAGE_SILENT
        for name, every in ACCOUNTS.items():
            if now < self.account_next.get(name, 0) or not (self.config.get("account_usage", True) or name == "claude" and silent):
                continue
            self.account_next[name] = now + every
            try:
                found = await asyncio.to_thread(getattr(accounts, name), self.claude_version)
            except accounts.Later as wait:
                self.account_next[name] = now + wait.seconds
                continue
            except accounts.Stale:
                if name == "claude" and self.claude_usage:
                    self.claude_usage["stale"] = True
                continue
            except (OSError, ValueError, KeyError, AttributeError, TypeError):
                continue
            if name == "claude" and found:
                self.claude_usage = {**self.claude_usage, **found, "stale": False, "at": int(time.time())}
                write_json(self.store, self.claude_usage)
            elif name == "codex":
                self._codex_limits(found, time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime()))
            elif name == "gemini":
                self.gemini_usage = found
        self._emit()

    async def poll(self):
        accounts_on = self.config.get("account_usage", True)
        if self.config.get("codex", True):
            self._codex()
            if time.time() - self.codex_read_at > 1800 and codex_app.executable() and not accounts_on:
                self.codex_read_at = time.time()
                self.codex_task = asyncio.create_task(self._codex_refresh())
        await asyncio.to_thread(self._claude_names)
        await asyncio.to_thread(self._ponytail)
        for key, s in list(self.sessions.items()):
            if s["status"] == "ended":
                continue
            if key[0] == "copilot":
                await asyncio.to_thread(self._copilot, s)
            elif key[0] == "gemini":
                await asyncio.to_thread(self._gemini, key, s)
        if not (self.account_task and not self.account_task.done()):
            self.account_task = asyncio.create_task(self._accounts())
        self._emit()


def _git(cwd, *args):
    flags = subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0
    done = subprocess.run(["git", "-C", cwd, *args], capture_output=True, timeout=10, creationflags=flags, env=clean_env())
    if done.returncode:
        raise OSError(done.stderr.decode("utf-8", "replace")[:200])
    return done.stdout.decode("utf-8", "replace")


def git_check(cwd, files, others):
    """Read-only git view of the files a session changed: still modified, already committed or reverted, or changed
    outside the agent. Attribution only holds when no other session works in the same repository."""
    root = _git(cwd, "rev-parse", "--show-toplevel").strip()
    if not root:
        return None
    changed, rename = set(), False
    for part in _git(root, "status", "--porcelain=v2", "-z", "--untracked-files=normal").split("\0"):
        if rename:
            rename = False
        elif part[:2] in ("1 ", "u "):
            changed.add(part.split(" ", 8 if part[0] == "1" else 10)[-1])
        elif part[:2] == "2 ":
            changed.add(part.split(" ", 9)[-1])
            rename = True
        elif part[:2] == "? ":
            changed.add(part[2:])
    counts = {}
    try:
        numstat = _git(root, "diff", "--numstat", "HEAD")
    except OSError:
        numstat = ""
    for line in numstat.splitlines():
        added, removed, name = (line.split("\t", 2) + ["", ""])[:3]
        counts[name] = {"add": int(added) if added.isdigit() else 0, "del": int(removed) if removed.isdigit() else 0}
    # Git returns a canonical worktree root; callers may use /var symlinks on
    # macOS or DOS short paths on Windows. Resolve absolute paths consistently.
    norm = lambda path: os.path.normcase(os.path.normpath(path))
    canonical = lambda path: norm(os.path.realpath(path))
    base = canonical(root)
    result, mine = {}, set()
    for file in files:
        full = canonical(file if os.path.isabs(file) else os.path.join(cwd, file))
        if not full.startswith(base + os.sep):
            continue
        rel = os.path.relpath(full, base).replace(os.sep, "/")
        match = next((c for c in changed if norm(c) == norm(rel)), None)
        mine.add(match or rel)
        result[file] = {"state": "modified" if match else "clean", **counts.get(match or rel, {})}
    shared = any((other := canonical(o)) == base or other.startswith(base + os.sep) for o in others if o)
    return {"root": root, "files": result, "outside": None if shared else sorted(changed - mine)[:30], "shared": shared}
