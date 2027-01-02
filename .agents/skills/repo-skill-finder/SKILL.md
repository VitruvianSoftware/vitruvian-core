---
name: repo-skill-finder
description: Finds the skills this repository keeps inside its apps, packages and tools, which are not listed here. Use FIRST, before answering or editing, when the task involves the devx CLI, Vitruvian Tabs (API, CLI, extension, infrastructure, tests, docs), the Pulumi library, God's Eye View pull requests, Antigravity plugins (hookify, ralph-loop, savvy-fleet, worktree-band and others), PagerDuty, Roborock, Tesla, the vrelay desktop relay, harness2, or editing app icons. Also use when no listed skill fits a task in this repository.
---

# Repo skill finder

Most skills in this repository sit next to the code they describe, where agents do not load them.

1. From the repository root, list them with their descriptions:

   ```sh
   git grep -A2 '^description:' -- '*/SKILL.md' ':!.agents/skills' ':!.opencode' ':!apps/cli/vitruvian-devx/.github' ':!apps/cli/vitruvian-devx/internal'
   ```

   The excluded folders only hold copies of skills that are listed anyway.

2. Pick the best match by its description and by the folder it is in. Several skills share a name
   across tools (`orchestrate`, `team-setup`), so choose the one for the tool you are running in.
3. Open that `SKILL.md` and follow it. Open a second one only if the task needs it.
4. If nothing fits, say so briefly and carry on without a skill.

`AGENTS.md`, at the root and in the folder you are working in, takes priority over any skill.
