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

//! One record per model request, for the app's activity log (`model.call`).
//! Port of Freefall's `activity.py`: counts and short names only, never prompt,
//! reply, typed text, or screen text.

use serde_json::{Value, json};

/// The longest string a record carries.
pub const MAX_TEXT: usize = 64;
/// Who writes model requests.
pub const SOURCES: &[&str] = &["planner", "decider", "helper"];
/// Vendors running on this computer (cost is 0.0, billing is `"local"`).
pub const LOCAL_VENDORS: &[&str] = &["ollama", "lmstudio"];
/// Scripted planners with no model behind them (cost is 0.0, billing is `"fake"`).
pub const FAKE_VENDORS: &[&str] = &["fake", "demo", "scripted"];
/// Vendors billed as a subscription plan (cost is None, billing is `"plan"`).
pub const PLAN_VENDORS: &[&str] = &["chatgpt", "codex"];

/// Timing and billing fields extracted from a model request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CallTiming {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
}

fn short(s: &str) -> String {
    s.chars().take(MAX_TEXT).collect()
}

/// `split_name`: `"openrouter:google/gemini-3.1-flash-lite"` -> `("openrouter", "google/gemini-3.1-flash-lite")`.
pub fn split_name(name: &str) -> (&str, &str) {
    match name.split_once(':') {
        Some((vendor, model)) => (vendor, model),
        None => (name, ""),
    }
}

/// `cost`: `(usd, billing)` where billing is `"reported"`, `"local"`, `"fake"`,
/// `"plan"`, or `"unknown"`.
pub fn cost(vendor: &str, timing: Option<&CallTiming>) -> (Option<f64>, &'static str) {
    if let Some(reported) = timing.and_then(|t| t.cost_usd)
        && reported.is_finite()
        && reported >= 0.0
    {
        return (Some(reported), "reported");
    }
    if LOCAL_VENDORS.contains(&vendor) {
        return (Some(0.0), "local");
    }
    if FAKE_VENDORS.contains(&vendor) {
        return (Some(0.0), "fake");
    }
    if PLAN_VENDORS.contains(&vendor) {
        return (None, "plan");
    }
    (None, "unknown")
}

/// `model_call`: build the `model.call` payload for one request.
pub fn model_call(
    source: &str,
    provider_name: &str,
    timing: Option<&CallTiming>,
    images: usize,
    task_id: Option<&str>,
    turn: Option<u32>,
    cmd_ids: &[&str],
) -> Result<Value, String> {
    if !SOURCES.contains(&source) {
        return Err(format!(
            "unknown model call source {}",
            freefall_pycompat::text::repr(source)
        ));
    }
    let (vendor, model) = split_name(provider_name);
    let (usd, billing) = cost(vendor, timing);
    Ok(json!({
        "task_id": task_id.map(short),
        "source": source,
        "provider": short(vendor),
        "model": short(model),
        "turn": turn,
        "images": images,
        "input_tokens": timing.and_then(|t| t.input_tokens),
        "output_tokens": timing.and_then(|t| t.output_tokens),
        "usd": usd,
        "billing": billing,
        "cmd_ids": cmd_ids.iter().map(|c| short(c)).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dollars_are_reported_free_or_unknown() {
        let with_cost = |c| CallTiming {
            input_tokens: Some(10),
            output_tokens: Some(2),
            cost_usd: c,
        };
        for (name, c, want_usd, want_billing) in [
            (
                "openrouter:google/gemini-3.1-flash-lite",
                Some(0.0021),
                Some(0.0021),
                "reported",
            ),
            (
                "openrouter:google/gemini-3.1-flash-lite",
                Some(0.0),
                Some(0.0),
                "reported",
            ),
            ("ollama:qwen2.5vl:7b", None, Some(0.0), "local"),
            ("lmstudio:qwen2.5-vl-7b", None, Some(0.0), "local"),
            ("fake:scripted", None, Some(0.0), "fake"),
            ("chatgpt:default", None, None, "plan"),
            ("anthropic:claude-sonnet-5-6", None, None, "unknown"),
            ("openai:gpt-5.5", Some(-1.0), None, "unknown"),
        ] {
            let r = model_call("planner", name, Some(&with_cost(c)), 1, None, None, &[]).unwrap();
            assert_eq!(r["usd"], json!(want_usd), "{name}");
            assert_eq!(r["billing"], want_billing, "{name}");
        }
    }

    #[test]
    fn record_is_counts_and_short_names_only() {
        let long_model = format!("openrouter:{}", "x".repeat(300));
        let long_cmd = "c".repeat(100);
        let r = model_call(
            "planner",
            &long_model,
            None,
            2,
            Some("7"),
            Some(3),
            &[&long_cmd],
        )
        .unwrap();
        assert_eq!(r["model"], "x".repeat(MAX_TEXT));
        assert_eq!(r["cmd_ids"], json!(["c".repeat(MAX_TEXT)]));
        assert_eq!(r["input_tokens"], Value::Null);
        assert_eq!(r["output_tokens"], Value::Null);
        assert_eq!(r["usd"], Value::Null);
        assert_eq!(r["billing"], "unknown");
        assert_eq!(r["task_id"], "7");
        assert_eq!(r["images"], 2);
        assert!(model_call("planner-ish", "fake:x", None, 0, None, None, &[]).is_err());
    }
}
