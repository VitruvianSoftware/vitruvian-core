---
name: pagerduty-runbook-author
description: Turn a solved PagerDuty incident into a reusable runbook. Use after an incident is resolved (or nearly) with no matching runbook, or when the matched runbook was missing steps, or when the user asks to write, draft or update a runbook.
---

# PagerDuty runbook author

A runbook is a Markdown file with YAML frontmatter. Later incidents are matched
against it by `match_runbook`, and an agent (or human) follows its sections.

Never include credentials, tokens, internal secrets, customer data or full log
dumps. Use placeholders (`<service>`, `<region>`) where values vary.

## 1. Gather the facts

From the incident and the conversation, collect:

- `get_incident`, `list_alerts_from_incident`, `list_incident_notes`: service
  name, alert keys, title/summary pattern, severity or priority.
- What the human and agent saw (symptoms) and checked (diagnostics).
- What fixed it (remediation), in exact repeatable steps.
- How recovery was confirmed (verification).
- What to do if it fails (rollback, escalation: who and where).

If something is unclear or was a one-time guess, ask the human rather than
inventing it. Leave out steps that did not help.

## 2. Draft

Use this shape:

```markdown
---
id: <kebab-case-id>
title: <short, specific title>
services: ["<service name>"]
alert_patterns: ["<regex or substring of the incident title or alert key>"]
autonomy: confirm       # always confirm when an agent saves it (see below)
tags: ["<topic>"]
---

## Symptoms
What fires and what you see. How to tell this case from a look-alike.

## Diagnostics
Read-only checks, each with the exact command or tool and what the output means.

## Remediation
Numbered, repeatable steps. One action per step. Say what each should change.

## Verification
Exact checks that prove recovery, with expected results and how long to wait.

## Rollback
How to undo each remediation step if it made things worse.

## Escalation
When to stop, and who to page.
```

Guidelines:

- Make `services` and `alert_patterns` as narrow as the evidence supports. A
  too-broad match makes the wrong runbook fire. Prefer service plus a specific
  alert key.
- Always write `autonomy` explicitly. A file that omits it loads as `auto`.
- Diagnostics must be read-only. Put anything that changes state in Remediation.
- Every Remediation step needs a way to check it worked.
- If a step could lose data or affect customers, say so in the step and keep
  the runbook at `confirm`.

## 3. Autonomy

Save new runbooks as `autonomy: confirm` (the agent runs read-only diagnostics
and proposes changes; the human approves each one). **Do not set `auto`.** The
`save_runbook` tool refuses it. Tell the human that to let agents handle this
incident alone next time, they should review the runbook and promote it
themselves: edit `autonomy` to `auto` in the file (best through a reviewed PR in
the team's runbook folder), or run `pdctl runbooks save --autonomy auto`.

## 4. Validate and save

1. `validate_runbook` with the draft. Fix anything it reports.
2. Show the draft to the human and wait for approval.
3. `save_runbook`. It writes to the personal runbook folder by default. To put it
   in the repo (`./docs/runbooks`) for the team, pass `scope: "repo"`, or tell the
   human to copy the file into the team's runbook folder in git.
   If the id already exists, show the difference and ask before using
   `replace: true`.
4. Optionally add a note to the incident (`[pdctl agent] resolve`) that runbook
   `<id>` was drafted from it.
