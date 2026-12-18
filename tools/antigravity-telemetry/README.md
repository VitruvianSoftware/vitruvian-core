<!--
Copyright (c) 2026 VitruvianSoftware

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
-->

# Antigravity & `agy` Telemetry System

A native Rust exporter (zero external crates beyond `//packages/pycompat`) that
streams AI coding metrics and traces from Antigravity, the `agy` CLI and Claude
Code to the homelab collector.

> **Vitruvian Atrium distribution:** On macOS nodes running Vitruvian Atrium,
> install the [Vitruvian Telemetry](../../apps/extensions/atrium/vitruvian-telemetry/README.md)
> Atrium extension (`dev.vitruvian.telemetry`), which embeds this library
> directly (`onLaunch`), retires any legacy `session_exporter.py` LaunchAgent
> automatically, and exposes live status and controls in the Dynamic Island.

> **How telemetry actually gets out.** `agy` has no OTLP exporter and reads no
> telemetry settings — verified against agy 1.2.7: its binary contains no
> `go.opentelemetry.io/otel/exporters` code, no `OTEL_*` environment handling,
> and no `telemetry` settings key. Everything here works by **tailing the
> transcript JSONL files** the agents already write, and posting OTLP to the
> collector. Earlier versions of this tool wrote lifecycle hooks into Gemini
> CLI's `~/.gemini/settings.json`; Google retired that CLI for individual
> accounts and `agy` never opens the file, so `setup` now *removes* them.

---

## Architecture Overview

```mermaid
flowchart TD
    subgraph Local["Local Machine (macOS / Linux)"]
        AGY["agy CLI<br/>(~/.gemini/antigravity-cli/brain/)"]
        IDE["Antigravity 2.0 / IDE<br/>(~/.gemini/antigravity{,-ide}/brain/)"]
        CC["Claude Code<br/>(~/.claude/projects/)"]
        Exporter["antigravity-telemetry-rs<br/>(Atrium extension or launchd: com.google.antigravity.telemetry)"]

        AGY -->|"transcript.jsonl"| Exporter
        IDE -->|"transcript.jsonl"| Exporter
        CC -->|"session jsonl"| Exporter
    end

    subgraph Homelab["Homelab K3s Cluster (GitOps Managed)"]
        OTel["OTel Collector<br/>(https://otel.lab.ipv1337.dev)"]
        Tempo[("Tempo — traces")]
        Prom[("Prometheus / Thanos — metrics")]
        Grafana["Grafana: AI Coding & Agent Telemetry<br/>(uid: antigravity)"]

        Exporter -->|"OTLP HTTP/JSON over Tailnet"| OTel
        OTel --> Tempo
        OTel --> Prom
        Prom --> Grafana
        Tempo --> Grafana
    end
```

Each surface is labelled separately, so the dashboard's `service` filter can
split them:

| `service` label | Source directory |
| :--- | :--- |
| `agy` | `~/.gemini/antigravity-cli/brain/` |
| `antigravity` | `~/.gemini/antigravity/brain/` |
| `antigravity-ide` | `~/.gemini/antigravity-ide/brain/` |
| `claude-code` | `~/.claude/projects/` |

---

## Quickstart

### 1. Install the exporter

```bash
bazel run //tools/antigravity-telemetry -- setup
```

This installs `antigravity-telemetry-rs` to `~/.gemini/hooks/`, removes any
legacy `session_exporter.py`, writes and loads the
`com.google.antigravity.telemetry` launchd job (KeepAlive, so it survives
reboots and crashes), and strips any dead telemetry hooks left in Gemini CLI's
`settings.json`.

### 2. Check health

```bash
bazel run //tools/antigravity-telemetry -- status
```

Reports whether `agy` is installed, how many transcripts each surface has, and
whether the exporter is running and the collector reachable.

### 3. Emit test telemetry

```bash
bazel run //tools/antigravity-telemetry -- emit \
  --tokens-input 10000 --tokens-output 2500 \
  --model gemini-3.8-flash --tool run_command --tool-latency-ms 180
```

### Backfill history

```bash
~/.gemini/hooks/antigravity-telemetry-rs session-exporter --backfill
```

---

## Grafana

The dashboard (uid `antigravity`) is provisioned by GitOps from
`gitops/argocd/platform/grafana-dashboards/antigravity.json`. Its `host` and
`service` template variables are `label_values()` queries, so a new surface
appears in the filter on its own once metrics arrive.

---

## Metrics Reference

| Metric Name | Type | Labels | Description |
| :--- | :--- | :--- | :--- |
| `antigravity_token_usage_total` | Counter | `host`, `service`, `model`, `token_type` (`input`, `output`, `thinking`, `cached`) | Cumulative tokens consumed |
| `antigravity_api_request_count_total` | Counter | `host`, `service`, `model`, `status_code` | LLM backend API requests |
| `antigravity_tool_call_count_total` | Counter | `host`, `service`, `tool_name`, `status` | Total tool executions |
| `antigravity_tool_call_latency_milliseconds` | Histogram | `host`, `service`, `tool_name`, `status`, `le` | Tool execution latency |
| `antigravity_session_count_total` | Counter | `host`, `service` | Conversations seen |
| `antigravity_active_session_count` | Gauge | `host`, `service` | Conversations active in the last 24h |
| `antigravity_subagent_spawn_count_total` | Counter | `host`, `service`, `subagent_type` | Subagents spawned |
| `antigravity_turn_count_total` | Counter | `host`, `service`, `model` | Agent turns executed |

The `antigravity_` prefix is kept deliberately: renaming it would orphan the
history already in Prometheus and Thanos.

---

## Native Rust port

`src/` is a std-only Rust port of every module here, built as one binary with
one subcommand per Python entry point:

```bash
bazel run //tools/antigravity-telemetry:antigravity-telemetry -- status
bazel run //tools/antigravity-telemetry:antigravity-telemetry -- session-exporter --once
echo '{"hook_event": "Stop"}' | bazel run //tools/antigravity-telemetry:antigravity-telemetry -- telemetry-hook
```

It sends the same OTLP JSON, writes the same state file and prints the same
output as the Python modules; `antigravity_telemetry_rs_parity_test.py` runs
both against a mock collector to hold that. One deliberate difference: its
`setup` installs the binary itself (`~/.gemini/hooks/antigravity-telemetry-rs`,
launchd running `session-exporter`) under the same launchd label, so it
replaces a Python-installed exporter in place. The Python modules stay the
default until the port has been run for real.

---

## Legacy pieces

`telemetry_hook.py`, `telemetry_loader.py` and the `export` subcommand
implement the Gemini CLI lifecycle-hook protocol. Nothing invokes them now —
they are retained because `export` is still a usable way to post a single
event from a script, and removing the modules would break that. They are not
installed by `setup`.

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for tools/antigravity-telemetry/src.

