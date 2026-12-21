# Antigravity plugins

Plugins for the Antigravity desktop app that we share across the team. Each
one lives in its own folder under `plugins/` and is the folder Antigravity
loads, so installing one is a link into `~/.gemini/config/plugins/`.

| Plugin | What it does |
| --- | --- |
| [`ext-marketplace`](plugins/ext-marketplace/README.md) | Lists installed and active extensions, dynamically toggles enabled/disabled state, and provides a one-click marketplace catalog to install or update extensions. |
| [`gh-watch`](plugins/gh-watch/README.md) | Watches pull requests and wakes the owning conversation when CI starts failing. |
| [`hookify`](plugins/hookify/README.md) | Creates and evaluates zero-code markdown/regex guardrails and tool-argument rewrites on `PreToolUse` and `Stop`. |
| [`live-context`](plugins/live-context/README.md) | Injects live GitHub PR/issue/git state and anti-drift response contracts as `PreInvocation` ephemeral messages, and verifies response shape on `Stop`. |
| [`ralph-loop`](plugins/ralph-loop/README.md) | Runs self-referential iterative development loops via `Stop` hooks until completion promises are met or max iterations are reached. |
| [`receipts-report`](plugins/receipts-report/README.md) | Analyzes local `transcript.jsonl` files and git history to surface token/step waste hotspots and generate HTML/CSV engineering impact receipts. |
| [`savvy-fleet`](plugins/savvy-fleet/README.md) | Tiered orchestrator-worker delivery workflow (`savvy-flow`) with a live subagent fleet progress, cost, and trajectory telemetry panel. |
| [`security-guidance`](plugins/security-guidance/README.md) | Three-layer AppSec guard: instant pattern warnings on edits, turn-end diff review on `Stop`, and pre-commit vulnerability checks. |
| [`vitruvian-dark-themes`](plugins/vitruvian-dark-themes/README.md) | Animated SVG wallpapers, Home glows, reading-column rails, and syntax palettes layered onto the `#101010` / `#007acc` dark mode palette. |
| [`vitruvian-orchestrator`](plugins/vitruvian-orchestrator/README.md) | Lead `orchestrate` skill for routing multi-domain tasks across the generated Vitruvian specialist subagent roster (live telemetry panel coming next). |
| [`worktree-band`](plugins/worktree-band/README.md) | Tracks the active feature branch, pull request checks, and worktree/Bazel disk usage with safe one-click cleanup after merge. |

These are not native macOS apps, so the release contract in
[`apps/desktop/AGENTS.md`](../desktop/AGENTS.md) (DMGs, Homebrew cask, downloads
catalog) does not apply to them.

## Writing a hook

Each plugin's hooks are std-only Rust in `hooks/src`, run through
`hooks/rust-hook.sh`, which builds them with `rustc` in the background and
caches the binary.

The shared plugin hook files are generated from single sources of truth by
`bazel run //apps/antigravity:hooks-gen -- --write` (do not edit the generated
plugin copies by hand; `-- --check` and `//apps/antigravity:hooks_drift_test`
fail on drift):

- [`hook_rust_hook.sh`](hook_rust_hook.sh) → `hooks/rust-hook.sh` in all 9 hook-bearing plugins
- [`hook_json_helper.rs`](hook_json_helper.rs) → `hooks/src/json.rs` in `hookify`, `live-context`, `ralph-loop`, and `security-guidance`

The launcher's test, [`hook_rust_hook_test.sh`](hook_rust_hook_test.sh), is not
copied into the plugins: it only runs under Bazel, so each plugin's
`:rust_hook_test` runs this one script against its own folder (`HOOKS_JSON`
and `PLUGIN_NAME` in the plugin's `BUILD`).

The hooks.json shape, each guard's tool list and each hook's fallback are pinned
in `//apps/antigravity:hooks_json_test`.

- **A hook must always print a JSON answer, never nothing.** The launcher
  treats empty output as a broken binary: it deletes it, rebuilds it, and
  answers with the hook's fallback. On `PreToolUse` an empty answer would let
  the call through, and `{}` denies it. If a hook has nothing to say, it
  prints the event's neutral answer: `{"decision":"allow"}` for `PreToolUse`
  and `Stop`, `{}` for the others.
- **The fallback is the answer when the hook cannot run** (no rustc, still
  building, a failed build). Word it so the agent and the user can tell the
  plugin is not running, and never use `{}` for `PreToolUse`.
