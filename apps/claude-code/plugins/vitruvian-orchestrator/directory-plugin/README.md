# Vitruvian Orchestrator Skills

A standalone multi-agent engineering workflow plugin for Claude Code. It provides the `/orchestrate` lead workflow skill and ten specialized subagent roles so complex tasks follow a structured five-phase lifecycle: **plan**, **design**, **delegate**, **review**, and **close**.

## What is included

- **`/orchestrate` skill (`skills/orchestrate/SKILL.md`)**: Guides the main Claude Code session to break multi-domain requests into self-contained work packages, write clear acceptance criteria, dispatch independent work in parallel using Claude Code's built-in `Agent` tool, and enforce adversarial QA, security, and acceptance reviews before finishing.
- **Ten specialist subagents (`agents/*.md`)**:
  - `lead`: Initiative triage, cross-domain decomposition, and final synthesis.
  - `developer`: Application code and shared library engineering.
  - `infrastructure`: Infrastructure-as-code, networking, routing, and cluster topology.
  - `build`: Build systems, dependency manifests, lockfiles, toolchains, and CI plumbing.
  - `operations`: Runtime health, observability, rollbacks, and deployment operations.
  - `qa`: Skeptical diff review, edge-case testing, regression coverage, and `PASS` / `PUSH_BACK` gates.
  - `security`: Security review for auth, secrets, access policies, and dependency risk.
  - `product`: Scope clarification and user acceptance testing (`ACCEPT` / `REJECT`).
  - `docs`: Technical documentation, guides, and operational runbooks.
  - `release`: Dependency sequencing, merge queue monitoring, and release readiness.

## How to use

Invoke `/orchestrate` in a Claude Code session when tackling a task that spans multiple domains, requires parallel implementation and test tracks, or benefits from independent QA and security review. You can also mention or delegate directly to any of the specialist subagents (`developer`, `qa`, `security`, `product`, `docs`, `infrastructure`, `build`, `operations`, `release`, or `lead`) through Claude Code's native subagent system.

## Data handling and privacy

This plugin contains only Markdown skill and agent prompt definitions. It includes no hooks, background daemons, shell wrappers, compiled binaries, or MCP servers, and it sends no telemetry or repository data to VitruvianSoftware or any external service. All execution happens inside your local Claude Code session using Claude Code's built-in tools.

## Companion edition

If you want the optional live task-board UI, spend tracker, and shared message board hooks, see the root of the [vitruvian-orchestrator-claude](https://github.com/VitruvianSoftware/vitruvian-orchestrator-claude) repository.
