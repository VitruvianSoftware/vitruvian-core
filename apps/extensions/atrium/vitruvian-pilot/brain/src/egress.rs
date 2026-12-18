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

//! Which providers and deciders a caller may pick (Freefall's
//! `safety/egress.py`, public #957).
//!
//! A caller that names a model for a task (an MCP client's `run_task`, the
//! client's `live.start`) chooses where screen frames and the microphone
//! go, so the brain checks the name against the user's own choice instead
//! of taking the caller's word:
//!
//! - the specs the brain itself runs with (provider, decider, live
//!   provider);
//! - the specs the user lists in `allowed_providers` / `allowed_deciders`
//!   (an entry without a model allows any model of that vendor; `*` allows
//!   any spec);
//! - specs that send nothing off this computer: the offline deciders, the
//!   scripted `fake` provider, and self-hosted servers (Ollama, LM Studio,
//!   vLLM, OpenAI-compatible, Nemotron) whose configured address is
//!   loopback.
//!
//! Anything else is refused with what is allowed, never swapped for another
//! backend. Pilot's brain has no caller that picks a model yet (no control
//! socket, no Live mode): this is ready for the first one.

use crate::providers::{Env, is_loopback};

/// Deciders that never call out.
const OFFLINE_DECIDERS: &[&str] = &["local", "heuristic", "none", "fake"];
/// Providers that replay a script and send nothing anywhere.
const OFFLINE_PROVIDERS: &[&str] = &["fake"];
/// Vendors that talk to a server the user runs: local only when its
/// configured address is loopback.
const SELF_HOSTED: &[&str] = &[
    "openai-compatible",
    "ollama",
    "lmstudio",
    "vllm",
    "nemotron",
];

/// What the user chose, which a caller may pick again. Not `Debug`: `env`
/// holds the API keys.
#[derive(Clone, Default)]
pub struct Choices {
    pub provider: String,
    pub decider: String,
    pub live_provider: String,
    pub allowed_providers: Vec<String>,
    pub allowed_deciders: Vec<String>,
    /// Where base URLs come from (FREEFALL_<VENDOR>_BASE_URL).
    pub env: Env,
}

/// What a spec is picked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Provider,
    Decider,
    LiveProvider,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Provider => "provider",
            Kind::Decider => "decider",
            Kind::LiveProvider => "live provider",
        }
    }
}

/// `split_spec`: vendor (lower case) and the rest, both trimmed.
fn split_spec(spec: &str) -> (String, String) {
    match spec.split_once(':') {
        Some((v, r)) => (v.trim().to_lowercase(), r.trim().to_string()),
        None => (spec.trim().to_lowercase(), String::new()),
    }
}

fn loopback_server(choices: &Choices, vendor: &str) -> bool {
    let Ok(mut url) = choices.env.base_url(vendor) else {
        return false;
    };
    if url.is_empty() && vendor == "nemotron" {
        url = "http://127.0.0.1:8000/v1".into(); // decide/nemotron.py's default
    }
    is_loopback(&crate::providers::http::host(&url))
}

/// `is_local`: the spec keeps everything on this computer.
pub fn is_local(kind: Kind, spec: &str, choices: &Choices) -> bool {
    let (vendor, rest) = split_spec(spec);
    if kind == Kind::Decider {
        if OFFLINE_DECIDERS.contains(&vendor.as_str()) {
            return true;
        }
        if vendor == "structured" {
            return !rest.is_empty() && is_local(Kind::Provider, &rest, choices);
        }
        return SELF_HOSTED.contains(&vendor.as_str()) && loopback_server(choices, &vendor);
    }
    if OFFLINE_PROVIDERS.contains(&vendor.as_str()) {
        return true;
    }
    SELF_HOSTED.contains(&vendor.as_str()) && loopback_server(choices, &vendor)
}

/// `_same`: `spec` is what `allowed` names (`*`: anything; no model: any
/// model of that vendor).
fn same(spec: &str, allowed: &str) -> bool {
    if allowed.trim() == "*" {
        return true;
    }
    let (vendor, rest) = split_spec(spec);
    let (a_vendor, a_rest) = split_spec(allowed);
    !a_vendor.is_empty() && vendor == a_vendor && (a_rest.is_empty() || rest == a_rest)
}

fn configured(kind: Kind, choices: &Choices) -> Vec<&str> {
    let (own, list) = match kind {
        Kind::Decider => (&choices.decider, &choices.allowed_deciders),
        Kind::LiveProvider => (&choices.live_provider, &choices.allowed_providers),
        Kind::Provider => (&choices.provider, &choices.allowed_providers),
    };
    std::iter::once(own.as_str())
        .chain(list.iter().map(String::as_str))
        .filter(|s| !s.trim().is_empty())
        .collect()
}

/// `check`: the spec (trimmed) when the user chose it or it stays on this
/// computer, else why not.
pub fn check(kind: Kind, spec: Option<&str>, choices: &Choices) -> Result<String, String> {
    let name = kind.name();
    let spec = match spec {
        Some(s) if !s.trim().is_empty() && s.chars().count() <= 256 => s.trim(),
        _ => return Err(format!("invalid {name}")),
    };
    let allowed = configured(kind, choices);
    if allowed.iter().any(|a| same(spec, a)) || is_local(kind, spec, choices) {
        return Ok(spec.to_string());
    }
    let setting = if kind == Kind::Decider {
        "allowed_deciders"
    } else {
        "allowed_providers"
    };
    let repr = freefall_pycompat::text::repr;
    Err(format!(
        "{name} {} is not allowed: a caller can choose only {} (add others to {setting} in your config) \
         or one that stays on this computer",
        repr(spec),
        allowed
            .iter()
            .map(|a| repr(a))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}
