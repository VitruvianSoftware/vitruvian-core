---
title: "Where to Find Vitruvian MCP Servers and Agent Harness Plugins"
description: >-
  Every Vitruvian MCP server and coding-agent plugin builds in one monorepo and
  publishes outward to standalone mirrors, registries, and harness directories.
  Here is everywhere you can install them today—plus the directories currently
  reviewing our submissions.
date: 2026-12-07 17:30:00 +0000
categories: [mcp, plugins, agents, claude-code, antigravity]
image: /images/mcp-plugin-distribution-map.svg
---

All of our MCP servers and coding-agent harness plugins live in one source tree inside [`vitruvian-core`](https://github.com/VitruvianSoftware/vitruvian-core), export cleanly to standalone GitHub mirror repositories via Copybara, and ship signed or checksum-verified releases outward to public registries.

Even if you never clone the monorepo, you can already install our tools from the Official MCP Registry, Glama, `mcpservers.org`, `TensorBlock/awesome-mcp-servers`, Gemini CLI Extensions, npm, and our self-hosted harness catalogs—while several manual review queues finish processing our latest submissions.

![Distribution architecture map separating live public MCP registries and agent marketplaces on top from submissions currently awaiting review or crawler sync below](/images/mcp-plugin-distribution-map.svg)
*Figure 1: Current public distribution map for Vitruvian MCP servers and agent plugins—solid green channels are live today, while dashed amber channels are actively awaiting manual moderation or upstream index crawls.*

---

## Live Today: Where You Can Find & Install Everything

### 1. The Official MCP Registry (`registry.modelcontextprotocol.io`)

Five Vitruvian MCP servers are active in the Official MCP Registry today, published directly from CI via GitHub Actions OIDC whenever a release ships:

- **`io.github.VitruvianSoftware/vitruvian-slack-mcp`** (`1.28.0`) — Rust MCP server for Slack with 47 read/write tools, OS-keychain credential storage, and OIDC-authenticated HTTP transport.
- **`io.github.VitruvianSoftware/vitruvian-roborock-mcp`** (`0.2.0`) — Local Rust daemon, CLI (`rrctl`), and MCP server for Roborock vacuums with cross-platform `.mcpb` bundles.
- **`io.github.VitruvianSoftware/vitruvian-tesla-mcp`** (`0.1.0`) — Single static Go binary (`teslactl`) and MCP server signing Tesla Fleet API commands in-process, with cross-platform `.mcpb` bundles.
- **`io.github.VitruvianSoftware/vitruvian-pagerduty-mcp`** (`0.1.9`) — Runbook-driven PagerDuty Rust CLI (`pdctl`), MCP wrapper, dashboard, and watcher proxying PagerDuty's hosted MCP server with cross-platform `.mcpb` bundles.
- **`io.github.VitruvianSoftware/vitruvian-desktop-relay-mcp`** (`0.1.16`) — Local MCP bridge for controlling Vitruvian Desktop Relay on macOS.

### 2. Glama (`glama.ai`)

Three servers are live on Glama, claimed, and backed by GitHub repositories:

- **[Vitruvian Slack MCP](https://glama.ai/mcp/servers/VitruvianSoftware/vitruvian-slack-mcp)** — Release `0.1.0` live (`Quality B · 3.4/5.0` across 47 tools, `License A`, `Maintenance B`, with one-click Deploy and Try in Browser enabled).
- **[Vitruvian Tesla MCP](https://glama.ai/mcp/servers/VitruvianSoftware/vitruvian-tesla-mcp)** — Release `0.1.0` live (`Quality B · 3.4/5.0` across 23 tools, `License A`, `Maintenance B`, Go `1.26.10` build test verified with `tools/list`, with one-click Deploy and Try in Browser enabled).
- **[Vitruvian PagerDuty MCP](https://glama.ai/mcp/servers/VitruvianSoftware/vitruvian-pagerduty-mcp)** — Indexed and claimed (`License A`, `Maintenance B`; awaiting hosted Glama release and TDQS capability scoring).

### 3. Curated MCP Directories (`mcpservers.org`, `wong2`, and `TensorBlock`)

- **`mcpservers.org` (which also covers `wong2/awesome-mcp-servers`):** All three submitted servers are approved and live: **[Vitruvian Slack MCP](https://mcpservers.org/servers/vitruviansoftware/vitruvian-slack-mcp)**, **[Vitruvian Roborock MCP](https://mcpservers.org/servers/vitruviansoftware/vitruvian-roborock-mcp)**, and **[Vitruvian Tesla MCP](https://mcpservers.org/servers/vitruviansoftware/vitruvian-tesla-mcp)**. (`wong2/awesome-mcp-servers` directs all new server submissions to `mcpservers.org/submit`.)
- **`TensorBlock/awesome-mcp-servers`:** All three submitted servers are merged into the catalog: `vitruvian-slack-mcp` ([PR #8373](https://github.com/TensorBlock/awesome-mcp-servers/pull/8373)), `vitruvian-roborock-mcp` ([PR #8376](https://github.com/TensorBlock/awesome-mcp-servers/pull/8376)), and `vitruvian-tesla-mcp` ([PR #8459](https://github.com/TensorBlock/awesome-mcp-servers/pull/8459)).

### 4. Google Gemini CLI Extensions (`geminicli.com`)

Four Vitruvian repositories are indexed on the [Google Gemini CLI Extensions directory](https://geminicli.com/extensions/):

- [`VitruvianSoftware/vitruvian-roborock-mcp`](https://github.com/VitruvianSoftware/vitruvian-roborock-mcp)
- [`VitruvianSoftware/vitruvian-tesla-mcp`](https://github.com/VitruvianSoftware/vitruvian-tesla-mcp)
- [`VitruvianSoftware/vitruvian-pagerduty-mcp`](https://github.com/VitruvianSoftware/vitruvian-pagerduty-mcp)
- [`VitruvianSoftware/vitruvian-code`](https://github.com/VitruvianSoftware/vitruvian-code)

### 5. Direct Agent Harness Marketplaces, npm, and GitHub Releases

Every MCP server and agent harness plugin can also be installed directly without waiting on third-party portals:

- **Vitruvian AI & Plugins Catalog:** Browse every extension, binary release link, and install snippet at [vitruviansoftware.dev/ai/](/ai/).
- **Claude Code (self-hosted marketplace):** Add our marketplace or any standalone mirror directly:
  ```bash
  claude plugin marketplace add VitruvianSoftware/vitruviansoftware.dev
  # or per-plugin mirrors:
  claude plugin marketplace add VitruvianSoftware/vitruvian-roborock-mcp
  claude plugin marketplace add VitruvianSoftware/vitruvian-tesla-mcp
  claude plugin marketplace add VitruvianSoftware/vitruvian-pagerduty-mcp
  claude plugin marketplace add VitruvianSoftware/vitruvian-orchestrator-claude
  ```
- **Antigravity (`agy`):** Install directly from each standalone GitHub mirror:
  ```bash
  agy plugin install https://github.com/VitruvianSoftware/gh-watch
  agy plugin install https://github.com/VitruvianSoftware/vitruvian-orchestrator-antigravity
  agy plugin install https://github.com/VitruvianSoftware/vitruvian-roborock-mcp
  agy plugin install https://github.com/VitruvianSoftware/vitruvian-tesla-mcp
  agy plugin install https://github.com/VitruvianSoftware/vitruvian-pagerduty-mcp/tree/main/plugin
  ```
- **OpenCode (npm):** Install [`@vitruviansoftware/opencode-vitruvian-orchestrator`](https://www.npmjs.com/package/@vitruviansoftware/opencode-vitruvian-orchestrator) from npm, or add our MCP servers directly with `opencode mcp add`.
- **Standalone GitHub Releases:** Prebuilt `macos-universal` and `linux-x86_64` tarballs, `.mcpb` bundles, and `.sha256` checksums are attached on [vitruvian-roborock-mcp releases](https://github.com/VitruvianSoftware/vitruvian-roborock-mcp/releases), [vitruvian-tesla-mcp releases](https://github.com/VitruvianSoftware/vitruvian-tesla-mcp/releases), [vitruvian-pagerduty-mcp releases](https://github.com/VitruvianSoftware/vitruvian-pagerduty-mcp/releases), and [vitruvian-slack-mcp](https://github.com/VitruvianSoftware/vitruvian-slack-mcp).

---

## In Review: Pending Approvals & Upstream Syncs

Several directories require human moderation, publisher verification, or periodic registry crawls. Here is what is currently in the queue:

| Channel | Items Waiting | Current Status |
| :--- | :--- | :--- |
| **Anthropic Claude Official Directory** | Verified Org (`Vitruvian Software, LLC`), then `vitruvian-roborock-mcp` & `vitruvian-tesla-mcp` | Domain `vitruviansoftware.dev` proven; initial Verified Organization request (`CASE-DBCE4502`) closed Dec 17 pending a first submitted plugin (re-apply opens Jan 1, 2027). Preparing a standalone skills-only Community plugin first to unlock verification for local MCP servers. |
| **Antigravity Official Marketplace** | `gh-watch`, `vitruvian-orchestrator-antigravity`, `vitruvian-roborock-mcp`, `vitruvian-tesla-mcp` | All 4 submitted through the Antigravity Partner Intake Form (installable today via GitHub URL). |
| **Glama (`glama.ai`)** | `vitruvian-roborock-mcp` listing & `vitruvian-pagerduty-mcp` TDQS score | Roborock submitted and awaiting Glama moderation; PagerDuty indexed (`License A`, `Maintenance B`) and awaiting hosted release/TDQS scoring. |
| **PulseMCP & GitHub MCP Registry** | All 5 MCP servers | Awaiting upstream catalog crawlers to index entries published on `registry.modelcontextprotocol.io`. |

> **Why `vitruvian-orchestrator` and `gh-watch` aren't in the Claude Official Directory:**
> [`gh-watch`](https://github.com/VitruvianSoftware/gh-watch) is built specifically for Antigravity's desktop hook inbox, while our Claude Code plugin [`vitruvian-orchestrator`](https://github.com/VitruvianSoftware/vitruvian-orchestrator-claude) uses client-side TSX harness hooks that intentionally spawn local subprocesses and track run state outside Anthropic's automated public directory sandbox rules. It stays first-class on our self-hosted Claude Code marketplace instead, with our [`VitruvianSoftware/vitruvian-orchestrator-claude`](https://github.com/VitruvianSoftware/vitruvian-orchestrator-claude) mirror kept under Anthropic's 50 MiB archive limit.

---

## Quick Reference by Project

| Project | Live Registries & Direct Install | Awaiting Approval / Sync |
| :--- | :--- | :--- |
| **[`vitruvian-slack-mcp`](https://github.com/VitruvianSoftware/vitruvian-slack-mcp)** | Official MCP Registry, [Glama](https://glama.ai/mcp/servers/VitruvianSoftware/vitruvian-slack-mcp), [mcpservers.org](https://mcpservers.org/servers/vitruviansoftware/vitruvian-slack-mcp), TensorBlock, [vitruviansoftware.dev/ai/](/ai/) | PulseMCP, GitHub MCP Registry |
| **[`vitruvian-roborock-mcp`](https://github.com/VitruvianSoftware/vitruvian-roborock-mcp)** | Official MCP Registry, [mcpservers.org](https://mcpservers.org/servers/vitruviansoftware/vitruvian-roborock-mcp), TensorBlock, Gemini CLI Extensions, GitHub Releases (`.mcpb`), Claude / `agy` | Glama review, Anthropic Claude Directory (pending org verification), Antigravity Marketplace, PulseMCP, GitHub MCP Registry |
| **[`vitruvian-tesla-mcp`](https://github.com/VitruvianSoftware/vitruvian-tesla-mcp)** | Official MCP Registry, [Glama](https://glama.ai/mcp/servers/VitruvianSoftware/vitruvian-tesla-mcp), [mcpservers.org](https://mcpservers.org/servers/vitruviansoftware/vitruvian-tesla-mcp), TensorBlock, Gemini CLI Extensions, GitHub Releases (`.mcpb`), `go install`, Claude / `agy` | Anthropic Claude Directory (pending org verification), Antigravity Marketplace, PulseMCP, GitHub MCP Registry |
| **[`vitruvian-pagerduty-mcp`](https://github.com/VitruvianSoftware/vitruvian-pagerduty-mcp)** | Official MCP Registry, [Glama](https://glama.ai/mcp/servers/VitruvianSoftware/vitruvian-pagerduty-mcp), Gemini CLI Extensions, GitHub Releases (`.mcpb`), Cargo, Claude / `agy` | Glama TDQS, PulseMCP, GitHub MCP Registry |
| **`vitruvian-desktop-relay-mcp`** | Official MCP Registry, [vitruviansoftware.dev/ai/](/ai/) | PulseMCP, GitHub MCP Registry |
| **`vitruvian-orchestrator`** | npm (OpenCode), `agy plugin install`, Claude Code self-hosted marketplace ([`vitruvian-orchestrator-claude`](https://github.com/VitruvianSoftware/vitruvian-orchestrator-claude)) | Antigravity Marketplace |
| **[`gh-watch`](https://github.com/VitruvianSoftware/gh-watch)** | `agy plugin install`, [vitruviansoftware.dev/ai/](/ai/) | Antigravity Marketplace |

As pending approvals clear, we keep our [AI & Plugins catalog](/ai/) updated automatically with the canonical install commands and release links.
