import { spawn } from "node:child_process";

const RELAY = {RELAY};
const EVENTS = {
  "session.created": "SessionStart",
  "session.idle": "Stop",
  "session.error": "StopFailure",
  "session.deleted": "SessionEnd",
  "session.execution.started": "UserPromptSubmit",
  "session.execution.succeeded": "Stop",
  "session.execution.failed": "StopFailure",
  "session.compacted": "PostCompact",
  "session.compaction.ended": "PostCompact",
  "permission.replied": "PermissionReplied",
  "question.replied": "PermissionReplied",
  "question.rejected": "PermissionReplied",
  "form.replied": "PermissionReplied",
  "form.cancelled": "PermissionReplied",
};
const PERMISSION_WAIT = 55000;
const QUESTION_WAIT = 600000;

function run(payload, wait) {
  return new Promise((resolve) => {
    let out = "";
    const finish = () => resolve(out);
    try {
      const child = spawn(RELAY[0], RELAY.slice(1), { stdio: ["pipe", wait ? "pipe" : "ignore", "ignore"], windowsHide: true });
      child.on("error", finish);
      child.stdin.on("error", () => {});
      child.stdout?.on("data", (chunk) => { out += chunk; });
      child.on("exit", finish);
      child.stdin.end(JSON.stringify(payload));
      if (!wait) { child.unref(); finish(); }
    } catch { finish(); }
  });
}

function ask(payload, ms) {
  let timer;
  return Promise.race([
    run(payload, true).finally(() => clearTimeout(timer)),
    new Promise((resolve) => {
      timer = setTimeout(() => resolve(""), ms);
      timer.unref?.();
    }),
  ]);
}

function answer(out) {
  try { return JSON.parse(out)?.hookSpecificOutput?.decision ?? null; } catch { return null; }
}

function decision(out) {
  const behavior = answer(out)?.behavior;
  return behavior === "allow" || behavior === "deny" ? behavior : "ask";
}

function mapFormFields(fields) {
  if (!Array.isArray(fields) || fields.length === 0) return null;
  const mapped = [];
  for (const field of fields) {
    if (!field || field.hidden) continue;
    if ((field.type !== "string" && field.type !== "multiselect") || !Array.isArray(field.options) || field.options.length === 0) {
      return null;
    }
    const labelToValue = new Map();
    const options = field.options.map((o) => {
      const label = String(o?.label ?? o?.value ?? "");
      const value = String(o?.value ?? o?.label ?? "");
      labelToValue.set(label, value);
      return { label, description: String(o?.description ?? "") };
    });
    mapped.push({
      key: String(field.key ?? ""),
      multi: field.type === "multiselect",
      labelToValue,
      question: {
        question: String(field.description || field.title || field.key || ""),
        header: String(field.title || field.key || ""),
        multiSelect: field.type === "multiselect",
        options,
      },
    });
  }
  return mapped.length ? mapped : null;
}

async function setup(ctx) {
  const directory = String(ctx?.location?.directory || "");
  const calls = new Map();
  const parents = new Map();
  const models = new Map();
  const asked = new Set();

  // Subagent sessions report under their parent session, as Claude Code subagents do.
  const who = (sessionID) => parents.has(sessionID)
    ? { session_id: parents.get(sessionID), agent_id: sessionID, agent_type: "subagent" }
    : { session_id: sessionID || "" };

  async function handlePermission(p) {
    if (!p?.id || !p?.sessionID || asked.has(p.id) || typeof ctx?.permission?.reply !== "function") return;
    asked.add(p.id);
    const out = await ask({
      hook_event_name: "PermissionRequest",
      ...who(p.sessionID),
      cwd: directory,
      tool_name: String(p.action || p.permission || p.type || ""),
      tool_input: { ...(p.metadata ?? {}), patterns: p.resources ?? p.patterns },
    }, PERMISSION_WAIT);
    const said = decision(out);
    if (said === "ask") return;
    const reply = said === "allow" ? "once" : "reject";
    try { await ctx.permission.reply({ sessionID: p.sessionID, requestID: p.id, decision: reply }); } catch {}
  }

  async function handleForm(form) {
    if (!form?.id || !form?.sessionID || asked.has(form.id) || typeof ctx?.session?.form?.reply !== "function") return;
    const mapped = mapFormFields(form.fields);
    if (!mapped) return;
    asked.add(form.id);
    const out = await ask({
      hook_event_name: "PermissionRequest",
      ...who(form.sessionID),
      cwd: directory,
      tool_name: "AskUserQuestion",
      tool_input: { questions: mapped.map((m) => m.question) },
    }, QUESTION_WAIT);
    const said = answer(out);
    if (said?.behavior === "allow" && Array.isArray(said.lists)) {
      const formAnswer = {};
      for (let i = 0; i < mapped.length; i += 1) {
        const m = mapped[i];
        const picked = Array.isArray(said.lists[i]) ? said.lists[i] : [];
        const values = picked.map((label) => m.labelToValue.get(label) ?? String(label));
        formAnswer[m.key] = m.multi ? values : (values[0] ?? "");
      }
      try { await ctx.session.form.reply({ sessionID: form.sessionID, formID: form.id, answer: formAnswer }); } catch {}
    } else if (said?.behavior === "deny" && typeof ctx?.session?.form?.cancel === "function") {
      try { await ctx.session.form.cancel({ sessionID: form.sessionID, formID: form.id }); } catch {}
    }
  }

  async function sendDiff(sessionID) {
    if (!sessionID || typeof ctx?.vcs?.diff !== "function") return;
    try {
      const res = await ctx.vcs.diff({ mode: "working" });
      const list = Array.isArray(res) ? res : Array.isArray(res?.data) ? res.data : [];
      const files = list.map((d) => ({
        file: String(d.file ?? d.path ?? ""),
        additions: d.additions,
        deletions: d.deletions,
        unifiedDiff: d.unifiedDiff ?? d.diff ?? d.patch ?? "",
      })).filter((d) => d.file);
      if (files.length) run({ hook_event_name: "SessionDiff", ...who(sessionID), cwd: directory, files });
    } catch {}
  }

  if (typeof ctx?.tool?.hook === "function") {
    await ctx.tool.hook("execute.before", (event) => {
      const callID = String(event?.callID || event?.id || "");
      const args = event?.input ?? {};
      if (callID) calls.set(callID, args);
      run({
        hook_event_name: "PreToolUse",
        ...who(event?.sessionID),
        cwd: directory,
        tool_name: String(event?.tool || ""),
        tool_input: args,
        tool_use_id: callID,
      });
    });
    await ctx.tool.hook("execute.after", (event) => {
      const callID = String(event?.callID || event?.id || "");
      const args = (callID && calls.get(callID)) ?? event?.input ?? {};
      if (callID) calls.delete(callID);
      const hookName = event?.status === "error" ? "PostToolUseFailure" : "PostToolUse";
      run({
        hook_event_name: hookName,
        ...who(event?.sessionID),
        cwd: directory,
        tool_name: String(event?.tool || ""),
        tool_input: args,
        tool_use_id: callID,
      });
    });
  }

  const controller = new AbortController();
  if (typeof ctx?.event?.subscribe === "function") {
    void (async () => {
      try {
        for await (const event of ctx.event.subscribe({ signal: controller.signal })) {
          const type = event?.type;
          const data = event?.data ?? event?.properties ?? {};
          if (type === "session.created") {
            const sid = data.sessionID || data.info?.id || "";
            const parentID = data.parentID || data.info?.parentID || "";
            const modelID = data.model?.id || data.info?.model?.id || "";
            if (sid && modelID) models.set(sid, String(modelID));
            if (parentID) {
              parents.set(sid, parentID);
              run({
                hook_event_name: "SubagentStart",
                session_id: parentID,
                agent_id: sid,
                agent_type: "subagent",
                agent_name: String(data.title || data.info?.title || ""),
                cwd: directory,
              });
              continue;
            }
            if (sid) run({ hook_event_name: "SessionStart", ...who(sid), cwd: directory });
            continue;
          }
          const sid = data.sessionID || data.form?.sessionID || data.info?.sessionID || data.info?.id || "";
          if (type === "session.model.selected" && sid && data.model?.id) {
            models.set(sid, String(data.model.id));
            continue;
          }
          if (type === "session.renamed" && sid && data.title && !parents.has(sid)) {
            run({ hook_event_name: "SessionUpdate", session_id: sid, cwd: directory, title: String(data.title) });
            continue;
          }
          if (type === "session.usage.updated" && sid && data.tokens && !parents.has(sid)) {
            run({
              hook_event_name: "SessionUpdate",
              session_id: sid,
              cwd: directory,
              tokens: data.tokens,
              cost: data.cost,
              model: models.get(sid) || "",
            });
            continue;
          }
          if (type === "session.compaction.started" && sid) {
            run({ hook_event_name: "PreCompact", ...who(sid), cwd: directory, trigger: String(data.reason || "auto") });
            continue;
          }
          if (type === "permission.asked") { void handlePermission(data); continue; }
          if (type === "form.created" && data.form) { void handleForm(data.form); continue; }
          if (parents.has(sid) && (type === "session.idle" || type === "session.execution.succeeded" || type === "session.execution.failed" || type === "session.error")) {
            run({ hook_event_name: "SubagentStop", session_id: parents.get(sid), agent_id: sid, cwd: directory });
            continue;
          }
          if (type === "session.deleted" && sid) {
            parents.delete(sid);
            models.delete(sid);
          }
          const name = EVENTS[type];
          if (name && sid) run({ hook_event_name: name, ...who(sid), cwd: directory });
          if ((type === "session.idle" || type === "session.execution.succeeded") && sid) void sendDiff(sid);
        }
      } catch {}
    })();
  }

  return () => controller.abort();
}

const WRITES = /write|edit|patch|bash|shell/i;

export const DashHubPlugin = async ({ directory = "", serverUrl } = {}) => {
  const calls = new Map();
  const parents = new Map();
  const asked = new Set();
  const base = serverUrl ? String(serverUrl).replace(/\/$/, "") : "";
  const post = async (paths, body) => {
    for (const path of paths) {
      try {
        const r = await fetch(base + path, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
        if (r.ok) return true;
      } catch {}
    }
    return false;
  };
  // Subagent sessions report under their parent session, as Claude Code subagents do.
  const who = (sessionID) => parents.has(sessionID)
    ? { session_id: parents.get(sessionID), agent_id: sessionID, agent_type: "subagent" }
    : { session_id: sessionID || "" };
  const tool = (input, extra = {}) => ({ ...who(input?.sessionID), cwd: directory, tool_name: String(input?.tool || ""), ...extra });

  async function permission(p) {
    // Older versions also call the permission.ask hook for the same request: give it the first turn.
    await new Promise((resolve) => setTimeout(resolve, 500));
    if (!p?.id || asked.has(p.id) || !base) return;
    asked.add(p.id);
    const out = await ask({ hook_event_name: "PermissionRequest", ...who(p.sessionID), cwd: directory,
      tool_name: String(p.permission || p.type || ""), tool_input: { ...(p.metadata ?? {}), patterns: p.patterns } }, PERMISSION_WAIT);
    const said = decision(out);
    if (said === "ask") return;
    const reply = said === "allow" ? (answer(out)?.remember === "session" ? "always" : "once") : "reject";
    await post([`/permission/${p.id}/reply`, `/api/session/${p.sessionID}/permission/${p.id}/reply`], { reply, decision: reply });
  }

  async function question(q) {
    if (!q?.id || asked.has(q.id) || !base) return;
    asked.add(q.id);
    const questions = (q.questions ?? []).map((x) => ({
      question: String(x.question ?? ""), header: String(x.header ?? ""), multiSelect: Boolean(x.multiple),
      options: (x.options ?? []).map((o) => ({ label: String(o.label ?? ""), description: String(o.description ?? "") })),
    }));
    const out = await ask({ hook_event_name: "PermissionRequest", ...who(q.sessionID), cwd: directory,
      tool_name: "AskUserQuestion", tool_input: { questions } }, QUESTION_WAIT);
    const said = answer(out);
    if (said?.behavior === "allow" && Array.isArray(said.lists)) {
      await post([`/question/${q.id}/reply`, `/api/session/${q.sessionID}/form/${q.id}/reply`], { answers: said.lists });
    } else if (said?.behavior === "deny") {
      await post([`/question/${q.id}/reject`, `/api/session/${q.sessionID}/form/${q.id}/reject`], {});
    }
  }

  async function diff(sessionID) {
    if (!base || !sessionID) return;
    try {
      const r = await fetch(`${base}/session/${sessionID}/diff`);
      const list = r.ok ? await r.json() : [];
      const files = (Array.isArray(list) ? list : []).map((d) => ({
        file: String(d.file ?? d.path ?? ""), additions: d.additions, deletions: d.deletions,
        unifiedDiff: d.unifiedDiff ?? d.diff ?? d.patch ?? "",
      })).filter((d) => d.file);
      if (files.length) run({ hook_event_name: "SessionDiff", ...who(sessionID), cwd: directory, files });
    } catch {}
  }

  return {
    event: async ({ event }) => {
      const props = event?.properties || {};
      const info = props.info || {};
      const type = event?.type;
      if (type === "session.created" && info.parentID) {
        parents.set(info.id, info.parentID);
        run({ hook_event_name: "SubagentStart", session_id: info.parentID, agent_id: info.id, agent_type: "subagent",
              agent_name: String(info.title || ""), cwd: directory });
        return;
      }
      const sid = props.sessionID || info.sessionID || info.id || "";
      if (parents.has(sid) && (type === "session.idle" || type === "session.error")) {
        run({ hook_event_name: "SubagentStop", session_id: parents.get(sid), agent_id: sid, cwd: directory });
        return;
      }
      if (type === "permission.asked" || type === "permission.updated") { void permission(props.id ? props : info); return; }
      if (type === "question.asked") { void question(props.id ? props : info); return; }
      if (type === "session.updated" && info.title && !parents.has(info.id)) {
        run({ hook_event_name: "SessionUpdate", session_id: info.id, cwd: directory, title: String(info.title) });
        return;
      }
      if (type === "message.updated" && info.role === "assistant" && info.tokens && !parents.has(info.sessionID)) {
        run({ hook_event_name: "SessionUpdate", session_id: info.sessionID, cwd: directory, tokens: info.tokens, cost: info.cost,
              model: String(info.modelID || "") });
        return;
      }
      const name = EVENTS[type];
      if (name) run({ hook_event_name: name, ...who(sid), cwd: directory });
      if (type === "session.idle") void diff(sid);
    },
    "tool.execute.before": async (input, output) => {
      if (input?.callID) calls.set(input.callID, output?.args ?? {});
      const payload = { hook_event_name: "PreToolUse", ...tool(input, { tool_input: output?.args ?? {}, tool_use_id: input?.callID }) };
      // DashHub reads the file before the tool changes it.
      if (WRITES.test(input?.tool ?? "")) await ask(payload, 1000);
      else run(payload);
    },
    "tool.execute.after": async (input, output) => {
      const args = calls.get(input?.callID) ?? {};
      calls.delete(input?.callID);
      const { files, filediff, diff, exists } = output?.metadata ?? {};
      run({ hook_event_name: "PostToolUse", ...tool(input, { tool_input: args, tool_use_id: input?.callID,
        tool_response: { metadata: { files, filediff, diff, exists } } }) });
    },
    "experimental.session.compacting": async (input) => {
      run({ hook_event_name: "PreCompact", ...who(input?.sessionID), cwd: directory, trigger: "auto" });
    },
    "permission.ask": async (permission, output) => {
      if (permission?.id) asked.add(permission.id);
      const out = await ask({ hook_event_name: "PermissionRequest", ...who(permission?.sessionID), cwd: directory,
        tool_name: String(permission?.type || permission?.permission || ""), tool_input: permission?.metadata ?? {} }, PERMISSION_WAIT);
      output.status = decision(out);
    },
  };
};

export default {
  id: "dashhub",
  setup,
  server: DashHubPlugin,
};
