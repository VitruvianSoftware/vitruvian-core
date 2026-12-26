// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Per-task token usage, cost estimation, local `metrics.jsonl` audit log,
//! and optional non-blocking OTLP/HTTP metrics forwarding compatible with
//! `vitruvian-telemetry` (`https://otel.lab.ipv1337.dev` or custom collector).

use std::fs::{DirBuilder, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::providers::Env;

/// Token counts accumulated over a planner call or task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl TokenUsage {
    pub fn add(&mut self, other: TokenUsage) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
    }

    pub fn total(self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// One finished task's telemetry row written to `metrics.jsonl` (0600).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskMetricRecord {
    pub ts: f64,
    pub kind: String,
    pub mode: String,
    pub provider: String,
    pub status: String,
    pub turns: u32,
    pub steps: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine_name: Option<String>,
}

/// Runtime telemetry sink configuration. Off by default (`Default::default()`)
/// so offline parity tests write zero files and make zero network requests.
#[derive(Debug, Clone, Default)]
pub struct TelemetryConfig {
    pub metrics_log: Option<PathBuf>,
    pub otlp_endpoint: Option<String>,
}

impl TelemetryConfig {
    pub fn from_env(env: &Env) -> TelemetryConfig {
        let metrics_log = env
            .get("FREEFALL_METRICS_LOG")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let otlp_endpoint = env
            .get("FREEFALL_OTLP_ENDPOINT")
            .map(str::trim)
            .filter(|s| is_safe_otlp_url(s))
            .map(|s| s.trim_end_matches('/').to_string());
        TelemetryConfig {
            metrics_log,
            otlp_endpoint,
        }
    }

    pub fn is_active(&self) -> bool {
        self.metrics_log.is_some() || self.otlp_endpoint.is_some()
    }
}

/// Accepts `https://` anywhere or `http://` on loopback only (no credentials).
pub fn is_safe_otlp_url(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() || u.contains('@') || u.chars().any(|c| c.is_control()) {
        return false;
    }
    if u.starts_with("https://") {
        return u.len() > "https://".len();
    }
    if let Some(rest) = u.strip_prefix("http://") {
        let host = rest.split(['/', ':']).next().unwrap_or("");
        return crate::providers::is_loopback(host);
    }
    false
}

/// Transparent USD cost estimate per 1M tokens `(input_per_m, output_per_m)`.
/// Local models and subscription harnesses are `$0.0` marginal API cost.
pub fn estimate_cost_usd(provider: &str, usage: TokenUsage) -> f64 {
    let lower = provider.to_ascii_lowercase();
    let (vendor, model) = lower.split_once(':').unwrap_or((lower.as_str(), ""));
    let (in_per_m, out_per_m) = match vendor {
        "ollama" | "omlx" | "lmstudio" | "vllm" | "fake" | "agy" | "claude-code" | "copilot"
        | "chatgpt" | "codex" => (0.0, 0.0),
        "anthropic" | "claude" => {
            if model.contains("haiku") {
                (0.80, 4.00)
            } else if model.contains("opus") {
                (15.00, 75.00)
            } else {
                (3.00, 15.00)
            }
        }
        "openai" | "openai-responses" | "azure" => {
            if model.contains("mini") || model.contains("nano") {
                (0.40, 1.60)
            } else {
                (2.50, 10.00)
            }
        }
        "gemini" | "google" | "gemini-computer-use" => {
            if model.contains("flash") || model.contains("lite") {
                (0.15, 0.60)
            } else {
                (1.25, 10.00)
            }
        }
        "deepseek" => (0.27, 1.10),
        "openrouter" | "vercel" | "trustedrouter" => (1.00, 4.00),
        _ => (0.0, 0.0),
    };
    let raw = (usage.input_tokens as f64 * in_per_m + usage.output_tokens as f64 * out_per_m)
        / 1_000_000.0;
    (raw * 100_000.0).round() / 100_000.0
}

/// Appends one JSONL record to `metrics.jsonl` (0600, best-effort, never panics).
pub fn append_metric(path: &std::path::Path, record: &TaskMetricRecord) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.exists()
    {
        let mut b = DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(parent)?;
    }
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    let raw = serde_json::to_value(record).map_err(std::io::Error::other)?;
    let scrubbed = crate::typed_text::scrub_obj(&raw, &[]);
    let line = serde_json::to_string(&scrubbed).map_err(std::io::Error::other)?;
    writeln!(file, "{line}")
}

/// Builds an OTLP/HTTP JSON `/v1/metrics` payload matching Vitruvian Telemetry's schema.
pub fn build_otlp_metrics_payload(record: &TaskMetricRecord) -> Value {
    let now_ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos().to_string())
        .unwrap_or_else(|_| "0".into());
    let attrs = json!([
        {"key": "pilot.kind", "value": {"stringValue": record.kind}},
        {"key": "pilot.mode", "value": {"stringValue": record.mode}},
        {"key": "pilot.provider", "value": {"stringValue": record.provider}},
        {"key": "pilot.status", "value": {"stringValue": record.status}},
    ]);
    let mut metrics = vec![
        json!({
            "name": "pilot.tasks.total",
            "unit": "1",
            "sum": {
                "aggregationTemporality": 1,
                "isMonotonic": true,
                "dataPoints": [{
                    "timeUnixNano": now_ns,
                    "asInt": "1",
                    "attributes": attrs,
                }]
            }
        }),
        json!({
            "name": "pilot.task.duration_ms",
            "unit": "ms",
            "gauge": {
                "dataPoints": [{
                    "timeUnixNano": now_ns,
                    "asDouble": record.duration_ms as f64,
                    "attributes": attrs,
                }]
            }
        }),
    ];
    if record.input_tokens > 0 || record.output_tokens > 0 {
        metrics.push(json!({
            "name": "pilot.tokens.total",
            "unit": "1",
            "sum": {
                "aggregationTemporality": 1,
                "isMonotonic": true,
                "dataPoints": [
                    {
                        "timeUnixNano": now_ns,
                        "asInt": record.input_tokens.to_string(),
                        "attributes": [
                            {"key": "token.type", "value": {"stringValue": "input"}},
                            {"key": "pilot.provider", "value": {"stringValue": record.provider}},
                        ],
                    },
                    {
                        "timeUnixNano": now_ns,
                        "asInt": record.output_tokens.to_string(),
                        "attributes": [
                            {"key": "token.type", "value": {"stringValue": "output"}},
                            {"key": "pilot.provider", "value": {"stringValue": record.provider}},
                        ],
                    },
                ]
            }
        }));
    }
    if record.cost_usd > 0.0 {
        metrics.push(json!({
            "name": "pilot.cost.usd",
            "unit": "USD",
            "sum": {
                "aggregationTemporality": 1,
                "isMonotonic": true,
                "dataPoints": [{
                    "timeUnixNano": now_ns,
                    "asDouble": record.cost_usd,
                    "attributes": [
                        {"key": "pilot.provider", "value": {"stringValue": record.provider}},
                    ],
                }]
            }
        }));
    }
    if let Some(name) = &record.routine_name {
        metrics.push(json!({
            "name": "pilot.routine.runs.total",
            "unit": "1",
            "sum": {
                "aggregationTemporality": 1,
                "isMonotonic": true,
                "dataPoints": [{
                    "timeUnixNano": now_ns,
                    "asInt": "1",
                    "attributes": [
                        {"key": "pilot.routine", "value": {"stringValue": name}},
                        {"key": "pilot.status", "value": {"stringValue": record.status}},
                    ],
                }]
            }
        }));
    }
    let payload = json!({
        "resourceMetrics": [{
            "resource": {
                "attributes": [
                    {"key": "service.name", "value": {"stringValue": "vitruvian-pilot"}},
                ]
            },
            "scopeMetrics": [{
                "scope": {"name": "dev.vitruvian.pilot"},
                "metrics": metrics,
            }]
        }]
    });
    crate::typed_text::scrub_obj(&payload, &[])
}

/// Records locally to `metrics.jsonl` and optionally spawns a short-timeout OTLP push.
pub fn record_task(cfg: &TelemetryConfig, record: TaskMetricRecord) {
    if let Some(path) = &cfg.metrics_log {
        let _ = append_metric(path, &record);
    }
    if let Some(endpoint) = cfg.otlp_endpoint.clone() {
        let payload = build_otlp_metrics_payload(&record);
        let url = if endpoint.ends_with("/v1/metrics") {
            endpoint
        } else {
            format!("{endpoint}/v1/metrics")
        };
        std::thread::Builder::new()
            .name("pilot-otlp".into())
            .spawn(move || {
                let agent = ureq::AgentBuilder::new()
                    .timeout(Duration::from_secs(2))
                    .build();
                let body = payload.to_string();
                let _ = agent
                    .post(&url)
                    .set("content-type", "application/json")
                    .send_string(&body);
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_zero_for_local_and_nonzero_for_cloud() {
        let u = TokenUsage {
            input_tokens: 100_000,
            output_tokens: 10_000,
        };
        assert_eq!(estimate_cost_usd("ollama:gemma4:26b", u), 0.0);
        assert_eq!(estimate_cost_usd("agy:helium-medium", u), 0.0);
        assert!(estimate_cost_usd("anthropic:claude-sonnet-4-6", u) > 0.4);
        assert!(estimate_cost_usd("gemini:gemini-2.5-flash", u) > 0.01);
    }

    #[test]
    fn otlp_url_validation_blocks_remote_http_and_creds() {
        assert!(is_safe_otlp_url("https://otel.lab.ipv1337.dev"));
        assert!(is_safe_otlp_url("http://127.0.0.1:4318"));
        assert!(!is_safe_otlp_url("http://otel.example.com:4318"));
        assert!(!is_safe_otlp_url("https://user:pass@otel.lab.ipv1337.dev"));
    }

    #[test]
    fn appends_metric_jsonl_and_builds_otlp_payload() {
        let dir = std::env::temp_dir().join(format!("pilot-telemetry-test-{}", std::process::id()));
        let path = dir.join("metrics.jsonl");
        let _ = std::fs::remove_dir_all(&dir);
        let rec = TaskMetricRecord {
            ts: 1234.5,
            kind: "workflow".into(),
            mode: "background".into(),
            provider: "anthropic:claude-sonnet-4-6".into(),
            status: "done".into(),
            turns: 2,
            steps: 4,
            input_tokens: 1200,
            output_tokens: 300,
            cost_usd: 0.0081,
            duration_ms: 2150,
            routine_name: Some("File expense".into()),
        };
        append_metric(&path, &rec).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        let back: TaskMetricRecord = serde_json::from_str(raw.trim()).unwrap();
        assert_eq!(back, rec);
        let otlp = build_otlp_metrics_payload(&rec);
        assert_eq!(
            otlp["resourceMetrics"][0]["resource"]["attributes"][0]["value"]["stringValue"],
            "vitruvian-pilot"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
