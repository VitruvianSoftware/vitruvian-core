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

//! Freefall's model adapters (`freefall/providers/`), for the models that
//! stream plain text: a `vendor:model` spec becomes a [`Model`] the session
//! plans with, as `get_provider` makes one in Python.
//!
//! | vendor | API |
//! |---|---|
//! | `openai`, `openai-responses` | OpenAI Responses |
//! | `anthropic`, `claude` | Anthropic Messages |
//! | `gemini`, `google` | Gemini `streamGenerateContent` |
//! | `openrouter`, `deepseek` | their Chat Completions |
//! | `ollama`, `lmstudio`, `vllm`, `openai-compatible` | any Chat Completions server |
//!
//! Each request, and the text or error made of each reply, matches the
//! Python adapter's (`tests/provider_parity.rs`). Keys come from the same
//! environment variables (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY` ...), base
//! URLs from `FREEFALL_<VENDOR>_BASE_URL`, with Python's refusal of a URL that
//! would send a key or a screenshot unencrypted.
//!
//! Not ported yet: the realtime and live (audio) adapters, Gemini computer
//! use, the Vercel gateway, and ChatGPT sign-in (`codex`). A reply is read
//! whole before its lines run; Python runs each line as it arrives.

pub mod codex;
pub mod gemini_computer_use;
pub mod harness;
pub(crate) mod http;
pub mod redact;

use std::collections::BTreeMap;
use std::sync::Mutex;

use base64::Engine as _;
use serde_json::{Map, Value, json};

use crate::frame::Frame;
use crate::planner::{Chunk, ModelCall, Planner};
use http::{Failure, Http, Stream, failure_text, host, safe_error_text, sse_json};
use redact::{configured_secrets, error_line, redact_provider_text};

/// The env vars each vendor's key is read from, first set wins
/// (`config.DEFAULT_KEY_ENVS`).
pub const KEY_ENVS: &[(&str, &[&str])] = &[
    ("openai", &["OPENAI_API_KEY"]),
    ("anthropic", &["ANTHROPIC_API_KEY", "CLAUDE_API_KEY"]),
    ("gemini", &["GEMINI_API_KEY", "GOOGLE_API_KEY"]),
    ("openrouter", &["OPENROUTER_API_KEY"]),
    ("deepseek", &["DEEPSEEK_API_KEY"]),
    ("vercel", &["AI_GATEWAY_API_KEY"]),
    ("trustedrouter", &["TRUSTEDROUTER_API_KEY"]),
    ("azure", &["AZURE_OPENAI_API_KEY"]),
    ("openai-compatible", &["OPENAI_COMPATIBLE_API_KEY"]),
    ("deepgram", &["DEEPGRAM_API_KEY"]),
    ("typesafe", &["TYPESAFE_API_KEY"]),
    ("dashscope", &["DASHSCOPE_API_KEY"]),
    ("dexter", &["FREEFALL_DEXTER_KEY"]),
];

/// `config.DEFAULT_BASE_URLS`.
const BASE_URLS: &[(&str, &str)] = &[
    ("openai", "https://api.openai.com/v1"),
    ("anthropic", "https://api.anthropic.com/v1"),
    ("gemini", "https://generativelanguage.googleapis.com/v1beta"),
    ("openrouter", "https://openrouter.ai/api/v1"),
    ("deepseek", "https://api.deepseek.com"),
    ("vercel", "https://ai-gateway.vercel.sh/v1"),
    ("trustedrouter", "https://api.trustedrouter.com/v1"),
    ("ollama", "http://localhost:11434/v1"),
    ("lmstudio", "http://localhost:1234/v1"),
    ("vllm", "http://localhost:8000/v1"),
    ("openai-compatible", "http://localhost:8000/v1"),
];

/// Every vendor Freefall knows (`providers.VENDORS`), for its error message.
const VENDORS: &[&str] = &[
    "anthropic",
    "chatgpt",
    "claude",
    "codex",
    "deepseek",
    "fake",
    "gemini",
    "gemini-computer-use",
    "gemini-live",
    "google",
    "lmstudio",
    "ollama",
    "openai",
    "openai-compatible",
    "openai-realtime",
    "openai-responses",
    "openrouter",
    "realtime",
    "vercel",
    "vllm",
];

/// Vendors Pilot adds to Freefall's (from OpenSky): Chat Completions with a
/// key. Not in `VENDORS`, so the unknown-vendor error stays Python's.
const PILOT_VENDORS: &[&str] = &["trustedrouter", "azure"];

/// An Azure OpenAI resource's address (`https://<name>.openai.azure.com`,
/// as OpenSky takes it) as the base of its v1 API: `/openai/v1` added
/// when it is not there. Anything else is not an Azure resource.
pub fn azure_base(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    let root = url.strip_suffix("/openai/v1").unwrap_or(url);
    // A proxy or test server on this Mac is taken as it is.
    if root
        .strip_prefix("http://")
        .and_then(|r| r.split(['/', ':']).next())
        .is_some_and(is_loopback)
    {
        return Ok(format!("{root}/openai/v1"));
    }
    let name = root
        .strip_prefix("https://")
        .and_then(|r| r.strip_suffix(".openai.azure.com"))
        .unwrap_or("");
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(
            "set FREEFALL_AZURE_BASE_URL to your Azure OpenAI resource, like https://<name>.openai.azure.com".into(),
        );
    }
    Ok(format!("{root}/openai/v1"))
}

/// `BrainConfig.max_tokens`.
const MAX_TOKENS: u32 = 600;
const ANTHROPIC_VERSION: &str = "2023-06-01";
const OLLAMA_PORT: u16 = 11434;

/// The environment the brain started with: where keys and base URLs come
/// from. Tests give their own instead of changing the process's.
#[derive(Clone, Default)]
pub struct Env(pub BTreeMap<String, String>);

impl Env {
    pub fn from_process() -> Env {
        Env(std::env::vars().collect())
    }

    /// A set, non-empty variable.
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }

    /// `Config.api_key(vendor)`.
    pub(crate) fn api_key(&self, vendor: &str) -> Option<String> {
        KEY_ENVS
            .iter()
            .find(|(v, _)| *v == vendor)
            .and_then(|(_, names)| names.iter().find_map(|n| self.get(n)))
            .map(str::to_string)
    }

    /// `Config.base_url(vendor)`: FREEFALL_<VENDOR>_BASE_URL or the default,
    /// without a trailing "/", refused when it would leak a key.
    pub(crate) fn base_url(&self, vendor: &str) -> Result<String, String> {
        let name = format!(
            "FREEFALL_{}_BASE_URL",
            vendor.to_uppercase().replace('-', "_")
        );
        let url = self
            .get(&name)
            .or_else(|| {
                BASE_URLS
                    .iter()
                    .find(|(v, _)| *v == vendor)
                    .map(|(_, u)| *u)
            })
            .unwrap_or("")
            .trim_end_matches('/')
            .to_string();
        if !url.is_empty() {
            check_base_url(
                vendor,
                &url,
                self.get("FREEFALL_ALLOW_CLEARTEXT_BASE_URL") == Some("1"),
            )?;
        }
        Ok(url)
    }
}

/// `config._is_loopback`: localhost, or an IP address on this Mac.
pub fn is_loopback(host: &str) -> bool {
    let name = host.trim_matches(['[', ']']).to_lowercase();
    let name = name.trim_end_matches('.');
    if name == "localhost" {
        return true;
    }
    match name.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback(),
        Ok(std::net::IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
            Some(v4) => v4.is_loopback(),
            None => ip.is_loopback(),
        },
        Err(_) => false,
    }
}

/// `config.check_base_url`: a URL keys and screenshots may be sent to. The
/// error never repeats the URL, which may hold a credential.
pub fn check_base_url(vendor: &str, url: &str, cleartext_ok: bool) -> Result<(), String> {
    let v = freefall_pycompat::text::repr(vendor);
    let (scheme, rest) = url.split_once("://").unwrap_or(("", ""));
    let netloc = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let hostport = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    // urlsplit's ValueError first: a bad IPv6 literal or port.
    if crate::point::urlsplit(url).is_err() {
        return Err(format!("base URL for {v} is not a valid URL"));
    }
    let (host, port) = match hostport.strip_prefix('[') {
        Some(inner) => match inner.split_once(']') {
            Some((h, tail)) => (h, tail.strip_prefix(':')),
            None => return Err(format!("base URL for {v} is not a valid URL")),
        },
        None => match hostport.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (hostport, None),
        },
    };
    if let Some(p) = port
        && !p.is_empty()
        && !(p.chars().all(|c| c.is_ascii_digit()) && p.parse::<u32>().is_ok_and(|n| n <= 65535))
    {
        return Err(format!("base URL for {v} is not a valid URL"));
    }
    if netloc.contains('@') {
        return Err(format!("base URL for {v} must not contain credentials"));
    }
    let scheme = scheme.to_lowercase();
    if !(scheme == "http" || scheme == "https") || host.is_empty() {
        return Err(format!(
            "base URL for {v} must be an http:// or https:// URL"
        ));
    }
    let host = host.to_lowercase();
    if scheme == "http" && !is_loopback(&host) && !cleartext_ok {
        return Err(format!(
            "base URL for {v} uses cleartext http:// to {}, which would send keys and screenshots \
             unencrypted; use https://, an SSH tunnel to a local port, or set FREEFALL_ALLOW_CLEARTEXT_BASE_URL=1",
            freefall_pycompat::text::repr(&host)
        ));
    }
    Ok(())
}

/// `commands.model_space`: the coordinate convention of a model id, for
/// adapters that serve many vendors' models. Qwen3-VL and Gemini use the
/// 0-1000 grid; others write pixels.
///
/// Pilot adds Gemma 4 to the grid models, which Freefall does not: asked to
/// click an OK button centred at (490, 325) in a 640x400 screenshot,
/// gemma4:26b on Ollama answered "click 752 810", the button's centre on
/// the grid, every turn, and every turn Freefall refused it as off screen.
pub fn model_space(model: &str) -> &'static str {
    let model = model.to_lowercase();
    let name = model.rsplit('/').next().unwrap_or(&model);
    let qwen3 = name
        .strip_prefix("qwen3-vl")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '-']));
    let gemma4 = name.starts_with("gemma4") || name.starts_with("gemma-4");
    if qwen3 || gemma4 || model.contains("gemini") {
        "norm1000"
    } else {
        "pixels"
    }
}

/// Error text shown to the user for Gemini stream errors is cut here (after scrubbing).
pub const GEMINI_ERROR_TEXT_LIMIT: usize = 400;
const GENERIC_INVALID_ARGUMENT: &str = "request contains an invalid argument";

/// `gemini.stream_error_text`: `STATUS: message` for an error object Gemini
/// sends inside a stream, scrubbed of keys and cut to [`GEMINI_ERROR_TEXT_LIMIT`].
pub fn gemini_stream_error_text(err: &Value, secrets: &[String]) -> String {
    let Some(map) = err.as_object() else {
        let raw = match err {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        return redact_provider_text(&raw, secrets)
            .chars()
            .take(GEMINI_ERROR_TEXT_LIMIT)
            .collect();
    };
    let status = [map.get("status"), map.get("code")]
        .into_iter()
        .flatten()
        .find(|v| match v {
            Value::Null | Value::Bool(false) => false,
            Value::String(s) => !s.is_empty(),
            Value::Number(n) => n.as_f64() != Some(0.0),
            _ => true,
        })
        .map_or_else(
            || "unknown".to_string(),
            |v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            },
        );
    let message = match map.get("message") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let text = if !message.is_empty() && !message.contains(&status) {
        format!("{status}: {message}")
    } else if !message.is_empty() {
        message
    } else {
        status
    };
    redact_provider_text(&text, secrets)
        .chars()
        .take(GEMINI_ERROR_TEXT_LIMIT)
        .collect()
}

/// `gemini.is_thinking_rejection`: true when an HTTP 400 error is about the
/// thinking setting or Google's generic invalid-argument message.
pub fn is_thinking_rejection(err: &str) -> bool {
    if !err.contains("HTTP 400") {
        return false;
    }
    let lower = err.to_lowercase();
    let trimmed = lower.trim_end();
    let stripped = match trimmed.strip_suffix(')') {
        Some(before) => match before.rfind('(') {
            Some(open) if !before[open + 1..].contains(')') => before[..open].trim_end(),
            _ => trimmed,
        },
        None => trimmed,
    };
    stripped.contains("think")
        || stripped
            .trim_end()
            .trim_end_matches('.')
            .ends_with(GENERIC_INVALID_ARGUMENT)
}

/// Claude 5 models think unless told not to and count thinking against `max_tokens`.
pub const ANTHROPIC_THINKING_HEADROOM: u32 = 2048;
pub const ANTHROPIC_MAX_OUTPUT_CAP: u32 = 128_000;

/// `anthropic.output_budget`: `max_tokens` for a reply of `max_tokens` visible tokens.
pub fn anthropic_output_budget(model: &str, max_tokens: u32) -> u32 {
    if !model.contains("claude") {
        return max_tokens;
    }
    static CLAUDE_GENERATION: std::sync::OnceLock<fancy_regex::Regex> = std::sync::OnceLock::new();
    let re = CLAUDE_GENERATION.get_or_init(|| {
        fancy_regex::Regex::new(r"claude-(?:[a-z]+-)?(\d+)").expect("valid claude regex")
    });
    if let Ok(Some(caps)) = re.captures(model)
        && let Some(m) = caps.get(1)
        && m.as_str().parse::<u32>().is_ok_and(|g| g < 5)
    {
        return max_tokens;
    }
    max_tokens.max(
        max_tokens
            .saturating_add(ANTHROPIC_THINKING_HEADROOM)
            .min(ANTHROPIC_MAX_OUTPUT_CAP),
    )
}

fn requires_unit_temperature(model: &str) -> bool {
    let leaf = model.rsplit('/').next().unwrap_or(model).to_lowercase();
    leaf.starts_with("kimi-")
}

/// `providers.spec_problem`: why a provider spec can never make a provider,
/// or None. Builds nothing and needs no key.
pub fn spec_problem(spec: &str) -> Option<String> {
    let (vendor, model) = split_spec(spec);
    if !VENDORS.contains(&vendor.as_str()) && !PILOT_VENDORS.contains(&vendor.as_str()) {
        return Some(format!(
            "unknown provider vendor {}; known: {}",
            freefall_pycompat::text::repr(&vendor),
            VENDORS.join(", ")
        ));
    }
    if model.is_empty() && !["fake", "chatgpt", "codex"].contains(&vendor.as_str()) {
        return Some(format!(
            "provider spec {} needs a model, e.g. {vendor}:<model>",
            freefall_pycompat::text::repr(spec)
        ));
    }
    None
}

/// `(major, minor)` of a Gemini model ID (`gemini._model_version`).
fn gemini_model_version(model: &str) -> (u32, u32) {
    let low = model.to_lowercase();
    let mut rest = low.as_str();
    while let Some(at) = rest.find("gemini-") {
        let after_prefix = &rest[at + "gemini-".len()..];
        let major: String = after_prefix
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if !major.is_empty() {
            let after = &after_prefix[major.len()..];
            let minor = after
                .strip_prefix('.')
                .map(|m| {
                    m.chars()
                        .take_while(char::is_ascii_digit)
                        .collect::<String>()
                })
                .filter(|m| !m.is_empty())
                .map_or(0, |m| m.parse().unwrap_or(0));
            return (major.parse().unwrap_or(2), minor);
        }
        rest = after_prefix;
    }
    if let Some((_, name)) = low.rsplit_once("gemini-")
        && !name.is_empty()
        && !name.chars().any(|c| c.is_ascii_digit())
    {
        return (4, 0);
    }
    (2, 0)
}

/// `gemini.supports_temperature`: false for models that deprecate `temperature`.
fn gemini_supports_temperature(model: &str) -> bool {
    let (major, minor) = gemini_model_version(model);
    if major >= 4 {
        return false;
    }
    if major == 3 && minor >= 5 {
        return !model.to_lowercase().contains("flash");
    }
    true
}

/// `gemini.default_thinking`: the lowest-latency thinking setting a model
/// takes, or none (keep the model's default).
pub fn gemini_thinking(model: &str) -> Option<Value> {
    let low = model.to_lowercase();
    let (major, minor) = gemini_model_version(model);
    if major >= 4 {
        if ["live", "image", "tts", "embedding", "decision"]
            .iter()
            .any(|t| low.contains(t))
        {
            return None;
        }
        return Some(json!({"thinkingLevel": "low"}));
    }
    if !low.contains("flash") {
        return None;
    }
    if major < 3 {
        return Some(json!({"thinkingBudget": 0}));
    }
    if major == 3 && minor >= 8 {
        return Some(json!({"thinkingLevel": "low"}));
    }
    Some(json!({"thinkingLevel": "minimal"}))
}

/// Which wire format a model speaks.
enum Api {
    Responses,
    Anthropic,
    /// Gemini, with the thinking setting it plans with: dropped for good
    /// once the API refused it and the retry without it answered.
    Gemini(Mutex<Option<Value>>),
    /// Chat Completions, with what the vendor adds to each request.
    Chat(Map<String, Value>),
    /// The Antigravity CLI over ACP, under its sandbox (Pilot's own).
    Harness(harness::Harness),
    /// Gemini's computer-use tool (`gemini_computer_use.py`).
    GeminiComputerUse(gemini_computer_use::ComputerUse),
}

/// A model to plan with: Python's `Provider`.
pub struct Model {
    api: Api,
    model: String,
    /// "openai:gpt-6-luna": what the session reports and errors name.
    name: String,
    vendor: String,
    key: Option<String>,
    base_url: String,
    space: &'static str,
    /// Values scrubbed from every error (`configured_secrets`).
    secrets: Vec<String>,
    http: Http,
    /// Cumulative token usage parsed from SSE responses since last `take_usage()`.
    usage: Mutex<crate::telemetry::TokenUsage>,
    /// Provider-reported USD cost for the last call (`usage.cost`), if reported.
    cost_usd: Mutex<Option<f64>>,
    /// The last reply stopped at the token limit (`timing.truncated`).
    truncated: std::sync::atomic::AtomicBool,
}

/// `split_spec`: "openrouter:google/gemini" -> ("openrouter", "google/gemini").
fn split_spec(spec: &str) -> (String, String) {
    match spec.split_once(':') {
        Some((vendor, rest)) => (vendor.trim().to_lowercase(), rest.trim().to_string()),
        None => (spec.trim().to_lowercase(), String::new()),
    }
}

impl Model {
    /// `get_provider(spec)`, reading keys and base URLs from `env`.
    pub fn from_spec(spec: &str, env: &Env) -> Result<Model, String> {
        let (vendor, model) = split_spec(spec);
        if let Some(kind) = harness::Kind::from_vendor(&vendor) {
            // Pilot's own: Freefall has no harness providers (agy, Copilot,
            // Claude Code), so they are not in Python's vendor list (its
            // errors stay Python's).
            // `chatgpt:` alone is Codex's default model, as in Freefall.
            let model = if kind == harness::Kind::Codex && model.is_empty() {
                "default".to_string()
            } else {
                model
            };
            if model.is_empty() {
                return Err(format!(
                    "provider spec {} needs a model, e.g. {vendor}:<model>",
                    freefall_pycompat::text::repr(&vendor)
                ));
            }
            let vendor = kind.vendor().to_string();
            return Ok(Model {
                api: Api::Harness(harness::Harness::new(kind, &model, env)?),
                space: if kind == harness::Kind::Codex {
                    "pixels"
                } else {
                    model_space(&model)
                },
                name: format!("{vendor}:{model}"),
                model,
                vendor,
                key: None,
                base_url: String::new(),
                secrets: vec![],
                http: Http::new(crate::session::BRAIN),
                usage: Mutex::default(),
                cost_usd: Mutex::new(None),
                truncated: Default::default(),
            });
        }
        if let Some(problem) = spec_problem(spec) {
            return Err(problem);
        }
        let secrets = configured_secrets(env.0.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        let make = |api, name: String, vendor: &str, key, base_url, space| Model {
            api,
            model: model.clone(),
            name,
            vendor: vendor.to_string(),
            key,
            base_url,
            space,
            secrets: secrets.clone(),
            http: Http::new(crate::session::BRAIN),
            usage: Mutex::default(),
            cost_usd: Mutex::new(None),
            truncated: Default::default(),
        };
        Ok(match vendor.as_str() {
            "openai" | "openai-responses" => {
                let base = env.base_url("openai")?;
                let base = if base.is_empty() {
                    "https://api.openai.com/v1".to_string()
                } else {
                    base
                };
                make(
                    Api::Responses,
                    format!("openai:{model}"),
                    "openai",
                    env.api_key("openai"),
                    base,
                    "pixels",
                )
            }
            "anthropic" | "claude" => make(
                Api::Anthropic,
                format!("anthropic:{model}"),
                "anthropic",
                env.api_key("anthropic"),
                env.base_url("anthropic")?,
                "pixels",
            ),
            "gemini" | "google" => {
                let model = model.strip_prefix("models/").unwrap_or(&model).to_string();
                let mut m = make(
                    Api::Gemini(Mutex::new(gemini_thinking(&model))),
                    format!("gemini:{model}"),
                    "gemini",
                    env.api_key("gemini"),
                    env.base_url("gemini")?,
                    "norm1000",
                );
                m.model = model;
                m
            }
            "openrouter" => {
                let mut extra = Map::new();
                extra.insert("reasoning".into(), json!({"enabled": false}));
                extra.insert("usage".into(), json!({"include": true}));
                make(
                    Api::Chat(extra),
                    format!("openrouter:{model}"),
                    "openrouter",
                    env.api_key("openrouter"),
                    env.base_url("openrouter")?,
                    model_space(&model),
                )
            }
            // Freefall's `vercel.py`: OpenAI Chat Completions at the gateway.
            "vercel" | "trustedrouter" => make(
                Api::Chat(Map::new()),
                format!("{vendor}:{model}"),
                &vendor,
                env.api_key(&vendor),
                env.base_url(&vendor)?,
                model_space(&model),
            ),
            // OpenSky's Azure OpenAI: the resource's v1 Chat Completions.
            "azure" => {
                let base = env.base_url("azure")?;
                make(
                    Api::Chat(Map::new()),
                    format!("azure:{model}"),
                    "azure",
                    env.api_key("azure"),
                    azure_base(&base)?,
                    model_space(&model),
                )
            }
            "gemini-computer-use" => {
                let cu = gemini_computer_use::ComputerUse::new(&model);
                let model = cu.model().to_string();
                let mut m = make(
                    Api::GeminiComputerUse(cu),
                    format!("gemini-computer-use:{model}"),
                    "gemini",
                    env.api_key("gemini"),
                    env.base_url("gemini")?,
                    "pixels",
                );
                m.model = model;
                m
            }
            "deepseek" => {
                let mut extra = Map::new();
                extra.insert("thinking".into(), json!({"type": "disabled"}));
                make(
                    Api::Chat(extra),
                    format!("deepseek:{model}"),
                    "deepseek",
                    env.api_key("deepseek"),
                    env.base_url("deepseek")?,
                    "norm1000",
                )
            }
            "ollama" | "lmstudio" | "vllm" | "openai-compatible" => {
                let key_vendor = if KEY_ENVS.iter().any(|(v, _)| *v == vendor) {
                    vendor.as_str()
                } else {
                    "openai-compatible"
                };
                let base = env.base_url(&vendor)?;
                let mut extra = Map::new();
                if is_ollama(&vendor, &base) {
                    // Thinking off: an Ollama thinking model spends seconds
                    // before its first command line. Both fields are sent;
                    // the Ollama version reads the one it knows.
                    extra.insert("reasoning_effort".into(), json!("none"));
                    extra.insert("think".into(), json!(false));
                }
                make(
                    Api::Chat(extra),
                    format!("{vendor}:{model}"),
                    &vendor,
                    env.api_key(key_vendor),
                    base,
                    model_space(&model),
                )
            }
            other => {
                return Err(format!(
                    "provider {} is not available in Vitruvian Pilot yet; use anthropic, azure, \
                     chatgpt, claude, deepseek, gemini, gemini-computer-use, google, lmstudio, ollama, openai, \
                     openai-compatible, openai-responses, openrouter, trustedrouter, vercel or vllm",
                    freefall_pycompat::text::repr(other)
                ));
            }
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// `commands.coordinate_space(provider, override)`: "auto" keeps the
    /// model's own convention; "pixels" or "norm1000" replaces it.
    pub fn with_coordinates(mut self, space: &str) -> Result<Model, String> {
        self.space = match space {
            "auto" => self.space,
            "pixels" => "pixels",
            "norm1000" => "norm1000",
            other => {
                return Err(format!(
                    "unknown coordinate space {}; use auto or one of ('pixels', 'norm1000')",
                    freefall_pycompat::text::repr(other)
                ));
            }
        };
        Ok(self)
    }

    /// One planner turn: the whole reply's text, or the error the call
    /// failed with, as `error_text` shows it.
    pub fn complete(&self, call: &ModelCall) -> Result<String, String> {
        self.complete_with(call, MAX_TOKENS)
    }

    /// `complete`, with a reply of at most `max_tokens` (the structured
    /// decider asks for 800).
    pub fn complete_with(&self, call: &ModelCall, max_tokens: u32) -> Result<String, String> {
        let mut text = String::new();
        self.stream_with(call, max_tokens, &mut |t| {
            text.push_str(t);
            true
        })?;
        Ok(text)
    }

    /// One planner turn as it arrives: each piece of the reply's text goes
    /// to `emit` as the server sends it, until `emit` answers false (the
    /// call stops reading there) or the reply ends. The error is the one the
    /// call failed with, as `error_text` shows it, after any text emitted.
    pub fn stream_with(
        &self,
        call: &ModelCall,
        max_tokens: u32,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let result = match &self.api {
            Api::Responses => self.responses(call, max_tokens, emit),
            Api::Anthropic => self.anthropic(call, max_tokens, emit),
            Api::Gemini(thinking) => self.gemini(call, thinking, max_tokens, emit),
            Api::Chat(extra) => self.chat(call, extra, max_tokens, emit),
            Api::Harness(h) => return h.stream(call, emit),
            Api::GeminiComputerUse(cu) => cu.stream(
                &self.http,
                &self.base_url,
                self.key.as_deref(),
                call,
                max_tokens,
                &self.secrets,
                emit,
            ),
        };
        result.map_err(|e| error_line(&e, &self.secrets, 300))
    }

    fn post(&self, url: &str, headers: &[(&str, String)], body: &Value) -> Result<Stream, Failure> {
        self.http.post(url, headers, body)
    }

    fn failed(&self, failure: Failure, url: &str) -> String {
        failure_text(failure, url, &self.secrets, 400, true)
    }

    // ── OpenAI Responses (`openai_responses.py`) ──────────────────────────

    fn responses(
        &self,
        call: &ModelCall,
        max_tokens: u32,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let mut items: Vec<Value> = call
            .messages
            .iter()
            .map(|m| json!({"role": m.role, "content": m.content}))
            .collect();
        if !call.images.is_empty() {
            let text = last_user_text(&mut items, "content");
            let mut parts: Vec<Value> = if text.is_empty() {
                vec![]
            } else {
                vec![json!({"type": "input_text", "text": text})]
            };
            parts.extend(
                call.images
                    .iter()
                    .map(|f| json!({"type": "input_image", "image_url": data_url(f)})),
            );
            items.last_mut().expect("a user item")["content"] = Value::Array(parts);
        }
        let body = json!({
            "model": self.model,
            "input": items,
            "stream": true,
            "store": false,
            "max_output_tokens": max_tokens,
        });
        let key = self
            .key
            .clone()
            .ok_or("no OpenAI API key (set OPENAI_API_KEY)")?;
        let url = format!("{}/responses", self.base_url);
        let host = host(&self.base_url);
        let headers = [
            ("authorization", format!("Bearer {key}")),
            ("content-type", "application/json".to_string()),
        ];
        let mut stream = match self.post(&url, &headers, &body) {
            Ok(s) => s,
            Err(f) => return Err(failure_text(f, &url, &self.secrets, 200, false)),
        };
        let mut saw_event = false;
        while let Some(line) = stream.line() {
            let line = line?;
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                stream.drain_tail();
                return Ok(());
            }
            let event: Value = serde_json::from_str(data)
                .map_err(|_| format!("{host} sent a reply that is not valid JSON"))?;
            saw_event = true;
            let Some(kind) = event
                .as_object()
                .and_then(|m| m.get("type"))
                .and_then(Value::as_str)
            else {
                return Err(format!("{host} sent a stream event with no type"));
            };
            match kind {
                "response.output_text.delta" => {
                    let Some(delta) = event.get("delta").and_then(Value::as_str) else {
                        return Err(format!("{host} sent a text delta that is not text"));
                    };
                    if !delta.is_empty() && !emit(delta) {
                        return Ok(());
                    }
                }
                "response.completed" => {
                    let Some(done) = event.get("response").and_then(Value::as_object) else {
                        return Err(format!(
                            "{host} sent a completed event with no response object"
                        ));
                    };
                    if let Some(u) = done.get("usage").and_then(Value::as_object) {
                        let inp = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                        let out = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                        if inp > 0 || out > 0 {
                            self.record_usage(inp, out);
                        }
                    }
                    stream.drain_tail();
                    return Ok(());
                }
                "error" | "response.failed" | "response.incomplete" | "response.refusal.done" => {
                    return Err(format!(
                        "OpenAI Responses: {kind}{}",
                        self.event_reason(&event)
                    ));
                }
                _ => {}
            }
        }
        if !saw_event {
            let kind = stream.content_type.split(';').next().unwrap_or("").trim();
            let kind = if kind.is_empty() {
                "no content type"
            } else {
                kind
            };
            return Err(format!("{host} sent no stream events (reply type {kind})"));
        }
        Err("Responses stream ended prematurely".into())
    }

    /// `_event_reason`: ": <message> (<code>)" of an error event, or "".
    fn event_reason(&self, event: &Value) -> String {
        let err = match event.get("error") {
            Some(e @ Value::Object(_)) => Some(e.clone()),
            _ => event.get("response").and_then(|r| {
                let e = r.get("error").filter(|e| !e.is_null() && *e != &json!({}));
                e.or(r.get("incomplete_details")).cloned()
            }),
        };
        match err {
            Some(err @ Value::Object(_)) => {
                let body = serde_json::to_vec(&json!({"error": err})).expect("JSON");
                let text = safe_error_text(&body, 200, &self.secrets);
                if text.is_empty() {
                    String::new()
                } else {
                    format!(": {text}")
                }
            }
            _ => String::new(),
        }
    }

    // ── Anthropic Messages (`anthropic.py`) ───────────────────────────────

    fn anthropic(
        &self,
        call: &ModelCall,
        max_tokens: u32,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let key = self
            .key
            .clone()
            .ok_or("no Anthropic API key (set ANTHROPIC_API_KEY)")?;
        let system = system_text(call);
        let mut convo: Vec<Value> = call
            .messages
            .iter()
            .filter(|m| m.role != "system")
            .map(|m| json!({"role": m.role, "content": [{"type": "text", "text": m.content}]}))
            .collect();
        if !call.images.is_empty() {
            if convo.last().is_none_or(|m| m["role"] != "user") {
                convo.push(json!({"role": "user", "content": []}));
            }
            let mut blocks: Vec<Value> = call
                .images
                .iter()
                .map(|f| {
                    json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": b64(f)}})
                })
                .collect();
            let last = convo.last_mut().expect("a user message");
            blocks.extend(last["content"].as_array().cloned().unwrap_or_default());
            last["content"] = Value::Array(blocks);
        }
        let mut body = json!({
            "model": self.model,
            "max_tokens": anthropic_output_budget(&self.model, max_tokens),
            "messages": convo,
            "stream": true,
        });
        if !system.is_empty() {
            body["system"] = json!(system);
        }
        let url = format!("{}/messages", self.base_url);
        let headers = [
            ("x-api-key", key),
            ("anthropic-version", ANTHROPIC_VERSION.to_string()),
            ("content-type", "application/json".to_string()),
        ];
        let mut stream = self
            .post(&url, &headers, &body)
            .map_err(|f| self.failed(f, &url))?;
        let mut stopped = false;
        sse_json(&mut stream, |ev| {
            match ev.get("type").and_then(Value::as_str) {
                Some("content_block_delta") => {
                    let Some(Value::Object(delta)) = ev.get("delta") else {
                        return Err("Anthropic sent an invalid content block delta".into());
                    };
                    if delta.get("type").and_then(Value::as_str) != Some("text_delta") {
                        return Ok(true);
                    }
                    match delta.get("text") {
                        Some(Value::String(t)) => {
                            if !t.is_empty() && !emit(t) {
                                // The brain wants no more: stop reading here.
                                stopped = true;
                                return Ok(false);
                            }
                        }
                        _ => return Err("Anthropic sent an invalid content block delta".into()),
                    }
                }
                Some("error") => {
                    let kind = ev.get("error").and_then(|e| e.get("type")).map_or(
                        "unknown".to_string(),
                        |t| match t {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        },
                    );
                    return Err(format!("Anthropic error: {kind}"));
                }
                Some("message_start") => {
                    if let Some(u) = ev.get("message").and_then(|m| m.get("usage")) {
                        let inp = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                        let out = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                        if inp > 0 || out > 0 {
                            self.record_usage(inp, out);
                        }
                    }
                }
                Some("message_delta") => {
                    self.note_end(
                        ev.get("delta").and_then(|d| d.get("stop_reason")),
                        "max_tokens",
                    );
                    if let Some(u) = ev.get("usage") {
                        let inp = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                        let out = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                        if inp > 0 || out > 0 {
                            self.record_usage(inp, out);
                        }
                    }
                }
                Some("message_stop") => {
                    stopped = true;
                    return Ok(false);
                }
                _ => {}
            }
            Ok(true)
        })?;
        if stopped {
            stream.drain_tail();
            Ok(())
        } else {
            Err("Anthropic stream ended before message_stop".into())
        }
    }

    // ── Gemini streamGenerateContent (`gemini.py`) ────────────────────────

    fn gemini(
        &self,
        call: &ModelCall,
        thinking: &Mutex<Option<Value>>,
        max_tokens: u32,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let key = self
            .key
            .clone()
            .ok_or("no Gemini API key (set GEMINI_API_KEY)")?;
        let system = system_text(call);
        let mut contents: Vec<Value> = call
            .messages
            .iter()
            .filter(|m| m.role != "system")
            .map(|m| {
                let role = if m.role == "assistant" {
                    "model"
                } else {
                    "user"
                };
                json!({"role": role, "parts": [{"text": m.content}]})
            })
            .collect();
        if !call.images.is_empty() {
            if contents.last().is_none_or(|c| c["role"] != "user") {
                contents.push(json!({"role": "user", "parts": []}));
            }
            let mut parts: Vec<Value> = call
                .images
                .iter()
                .map(|f| json!({"inline_data": {"mime_type": "image/jpeg", "data": b64(f)}}))
                .collect();
            let last = contents.last_mut().expect("a user turn");
            parts.extend(last["parts"].as_array().cloned().unwrap_or_default());
            last["parts"] = Value::Array(parts);
        }
        let planned = thinking.lock().unwrap().clone();
        let mut generation = json!({
            "maxOutputTokens": gemini_output_budget(u64::from(max_tokens), planned.as_ref()),
        });
        if gemini_supports_temperature(&self.model) {
            generation["temperature"] = json!(0.2);
        }
        if let Some(t) = &planned {
            generation["thinkingConfig"] = t.clone();
        }
        let mut body = json!({"contents": contents, "generationConfig": generation});
        if !system.is_empty() {
            body["systemInstruction"] = json!({"parts": [{"text": system}]});
        }
        let url = format!(
            "{}/models/{}:streamGenerateContent?alt=sse",
            self.base_url, self.model
        );
        let headers = [
            ("x-goog-api-key", key),
            ("content-type", "application/json".to_string()),
        ];
        let mut retried = false;
        loop {
            let mut yielded = false;
            let attempt = self
                .post(&url, &headers, &body)
                .map_err(|f| self.failed(f, &url))
                .and_then(|mut stream| {
                    sse_json(&mut stream, |ev| {
                        if let Some(err) = ev.get("error") {
                            return Err(format!(
                                "Gemini error: {}",
                                gemini_stream_error_text(err, &self.secrets)
                            ));
                        }
                        if let Some(u) = ev.get("usageMetadata") {
                            let inp = u
                                .get("promptTokenCount")
                                .and_then(Value::as_u64)
                                .unwrap_or(0);
                            let out = u
                                .get("candidatesTokenCount")
                                .and_then(Value::as_u64)
                                .unwrap_or(0);
                            if inp > 0 || out > 0 {
                                self.set_turn_usage_max(inp, out);
                            }
                        }
                        for cand in ev
                            .get("candidates")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                        {
                            let parts = cand.get("content").and_then(|c| c.get("parts"));
                            for part in parts.and_then(Value::as_array).into_iter().flatten() {
                                let Some(t) = part.get("text").and_then(Value::as_str) else {
                                    continue;
                                };
                                let thought = part.get("thought").is_some_and(|v| match v {
                                    Value::Null | Value::Bool(false) => false,
                                    Value::String(s) => !s.is_empty(),
                                    Value::Number(n) => n.as_f64() != Some(0.0),
                                    _ => true,
                                });
                                if t.is_empty() || thought {
                                    continue;
                                }
                                if !yielded {
                                    yielded = !retried || !t.chars().all(char::is_whitespace);
                                }
                                if !emit(t) {
                                    return Ok(false);
                                }
                            }
                            self.note_end(cand.get("finishReason"), "MAX_TOKENS");
                        }
                        Ok(true)
                    })
                });
            match attempt {
                Ok(()) => {
                    if retried && yielded {
                        *thinking.lock().unwrap() = None;
                    }
                    return Ok(());
                }
                // Some models reject a thinking setting with HTTP 400: drop it
                // once and retry, reusing the frames encoded for this turn.
                Err(e)
                    if !yielded
                        && !retried
                        && is_thinking_rejection(&e)
                        && body["generationConfig"]
                            .as_object_mut()
                            .and_then(|g| g.remove("thinkingConfig"))
                            .is_some() =>
                {
                    retried = true;
                }
                Err(e) => return Err(e),
            }
        }
    }

    // ── Chat Completions (`openai_compatible.py` and its subclasses) ──────

    fn chat(
        &self,
        call: &ModelCall,
        extra: &Map<String, Value>,
        max_tokens: u32,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        if self.base_url.is_empty() {
            return Err(format!("no base URL for {}", self.vendor));
        }
        let mut headers = vec![("content-type", "application/json".to_string())];
        match (self.vendor.as_str(), &self.key) {
            ("openrouter", None) => {
                return Err("no OpenRouter API key (set OPENROUTER_API_KEY)".into());
            }
            ("deepseek", None) => return Err("no DeepSeek API key (set DEEPSEEK_API_KEY)".into()),
            ("vercel", None) => {
                return Err("no Vercel AI Gateway key (set AI_GATEWAY_API_KEY)".into());
            }
            ("trustedrouter", None) => {
                return Err("no TrustedRouter API key (set TRUSTEDROUTER_API_KEY)".into());
            }
            ("azure", None) => {
                return Err("no Azure OpenAI API key (set AZURE_OPENAI_API_KEY)".into());
            }
            ("azure", Some(key)) => {
                // Azure takes its key as api-key; OpenSky sends it as a bearer.
                headers.push(("api-key", key.clone()));
                headers.push(("authorization", format!("Bearer {key}")));
            }
            (_, Some(key)) => headers.push(("authorization", format!("Bearer {key}"))),
            (_, None) => {}
        }
        if self.vendor == "openrouter" {
            // OpenRouter's app attribution: Pilot names itself.
            headers.push(("x-title", "Vitruvian Pilot".to_string()));
        }
        let mut out: Vec<Value> = call
            .messages
            .iter()
            .map(|m| json!({"role": m.role, "content": m.content}))
            .collect();
        if !call.images.is_empty() {
            let text = last_user_text(&mut out, "content");
            let mut parts: Vec<Value> = call
                .images
                .iter()
                .map(|f| json!({"type": "image_url", "image_url": {"url": data_url(f)}}))
                .collect();
            if !text.is_empty() {
                parts.push(json!({"type": "text", "text": text}));
            }
            out.last_mut().expect("a user message")["content"] = Value::Array(parts);
        }
        let mut body = json!({
            "model": self.model,
            "messages": out,
            "stream": true,
            "max_tokens": max_tokens,
            "temperature": if requires_unit_temperature(&self.model) { json!(1) } else { json!(0.2) },
            "stream_options": {"include_usage": true},
        });
        for (k, v) in extra {
            body[k] = v.clone();
        }
        let url = format!("{}/chat/completions", self.base_url);
        let mut stream = self
            .post(&url, &headers, &body)
            .map_err(|f| self.failed(f, &url))?;
        sse_json(&mut stream, |ev| {
            if let Some(err) = ev.get("error") {
                let msg = match err {
                    Value::Object(m) => match m.get("message") {
                        Some(Value::String(s)) => s.clone(),
                        None => String::new(),
                        Some(other) => other.to_string(),
                    },
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                let msg: String = redact_provider_text(&msg, &self.secrets)
                    .chars()
                    .take(200)
                    .collect();
                return Err(format!("{} error: {msg}", self.vendor));
            }
            if let Some(u) = ev.get("usage") {
                let inp = u.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0);
                let out = u
                    .get("completion_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if inp > 0 || out > 0 {
                    self.record_usage(inp, out);
                }
                if let Some(cost) = u.get("cost").and_then(Value::as_f64)
                    && cost.is_finite()
                    && cost >= 0.0
                {
                    *self.cost_usd.lock().unwrap() = Some(cost);
                }
            }
            for choice in ev
                .get("choices")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(t) = choice
                    .get("delta")
                    .and_then(|d| d.get("content"))
                    .and_then(Value::as_str)
                    && !t.is_empty()
                    && !emit(t)
                {
                    return Ok(false);
                }
                self.note_end(choice.get("finish_reason"), "length");
            }
            Ok(true)
        })
    }

    /// Notes a reply that stopped at the token limit.
    fn note_end(&self, reason: Option<&Value>, limit: &str) {
        if reason.and_then(Value::as_str) == Some(limit) {
            self.truncated
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    fn record_usage(&self, input: u64, output: u64) {
        let mut u = self.usage.lock().unwrap();
        u.input_tokens = u.input_tokens.saturating_add(input);
        u.output_tokens = u.output_tokens.saturating_add(output);
    }

    /// Take the provider-reported USD cost for the last call (`usage.cost`).
    pub fn take_cost_usd(&self) -> Option<f64> {
        self.cost_usd.lock().unwrap().take()
    }

    /// Gemini repeats cumulative `usageMetadata` on multiple SSE chunks; keep
    /// the highest observed count for the turn rather than double-counting.
    fn set_turn_usage_max(&self, input: u64, output: u64) {
        let mut u = self.usage.lock().unwrap();
        if input > u.input_tokens {
            u.input_tokens = input;
        }
        if output > u.output_tokens {
            u.output_tokens = output;
        }
    }
}

impl Planner for Model {
    fn provider(&self) -> &str {
        &self.name
    }

    fn coordinate_space(&self) -> &str {
        self.space
    }

    fn stream(&self, call: &ModelCall, sink: &mut dyn FnMut(Chunk) -> bool) -> Result<(), String> {
        self.take_truncated();
        self.stream_with(call, MAX_TOKENS, &mut |t| sink(Chunk::Plain(t.into())))
    }

    fn take_truncated(&self) -> bool {
        self.truncated
            .swap(false, std::sync::atomic::Ordering::SeqCst)
    }

    fn take_usage(&self) -> Option<crate::telemetry::TokenUsage> {
        let mut u = self.usage.lock().unwrap();
        let out = *u;
        *u = crate::telemetry::TokenUsage::default();
        (out.total() > 0).then_some(out)
    }
}

/// `is_ollama`: the `ollama:` spec, or any compatible spec at Ollama's port
/// on this Mac.
fn is_ollama(vendor: &str, base_url: &str) -> bool {
    if vendor == "ollama" {
        return true;
    }
    let rest = base_url.split_once("://").map_or(base_url, |(_, r)| r);
    let netloc = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let port = netloc
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok());
    port == Some(OLLAMA_PORT) && is_loopback(&host(base_url))
}

/// The system messages joined, as Anthropic and Gemini take them apart.
fn system_text(call: &ModelCall) -> String {
    call.messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Makes sure the last item is a user message and returns its text, for
/// the images to join (an empty user message is added when it is not).
fn last_user_text(items: &mut Vec<Value>, field: &str) -> String {
    if items.last().is_none_or(|m| m["role"] != "user") {
        items.push(json!({"role": "user", field: ""}));
    }
    items.last().expect("a user item")[field]
        .as_str()
        .unwrap_or("")
        .to_string()
}

fn b64(f: &Frame) -> String {
    base64::engine::general_purpose::STANDARD.encode(&f.jpeg)
}

pub(crate) fn data_url(f: &Frame) -> String {
    format!("data:image/jpeg;base64,{}", b64(f))
}

/// Gemini counts thinking tokens against maxOutputTokens: with a budget below
/// what a thinking model spent it returned no text (MAX_TOKENS). A model that
/// may think gets this much room on top of the turn's own max_tokens
/// (gemini.py `THINKING_HEADROOM`); unused room costs nothing.
const GEMINI_THINKING_HEADROOM: u64 = 2048;
/// The lowest output cap among current Gemini models (`MAX_OUTPUT_CAP`).
const GEMINI_MAX_OUTPUT_CAP: u64 = 32768;

/// gemini.py `output_budget`: maxOutputTokens for a turn of `max_tokens`
/// visible tokens. No headroom when thinking is off (thinkingBudget 0) or
/// minimal; otherwise the model may think, at the level asked or its own.
fn gemini_output_budget(max_tokens: u64, thinking: Option<&Value>) -> u64 {
    if let Some(t) = thinking
        && (t.get("thinkingBudget").and_then(Value::as_i64) == Some(0)
            || t.get("thinkingLevel").and_then(Value::as_str) == Some("minimal"))
    {
        return max_tokens;
    }
    max_tokens.max((max_tokens + GEMINI_THINKING_HEADROOM).min(GEMINI_MAX_OUTPUT_CAP))
}

#[cfg(test)]
mod tests {
    /// `[::1].evil.com` is no address of this Mac, and no address at all.
    #[test]
    fn a_name_after_a_bracketed_address_is_not_a_url() {
        for url in ["http://[::1].evil.com", "https://[::1].evil.com/v1"] {
            assert!(check_base_url("ollama", url, false).is_err(), "{url}");
        }
        assert!(check_base_url("ollama", "http://[::1]:11434", false).is_ok());
    }

    #[test]
    fn azure_takes_its_resource_address_only() {
        use super::azure_base;
        assert_eq!(
            azure_base("https://acme.openai.azure.com").unwrap(),
            "https://acme.openai.azure.com/openai/v1"
        );
        assert_eq!(
            azure_base("https://acme-eu.openai.azure.com/openai/v1/").unwrap(),
            "https://acme-eu.openai.azure.com/openai/v1"
        );
        for bad in [
            "",
            "http://acme.openai.azure.com",
            "https://openai.azure.com",
            "https://acme.openai.azure.com.evil.example",
            "https://a.b.openai.azure.com",
            "https://evil.example/acme.openai.azure.com",
        ] {
            assert!(azure_base(bad).is_err(), "{bad}");
        }
    }

    use super::*;

    #[test]
    fn model_space_follows_the_model_id() {
        assert_eq!(model_space("qwen/qwen3-vl-235b-a22b-instruct"), "norm1000");
        assert_eq!(model_space("qwen3-vl:8b"), "norm1000");
        assert_eq!(model_space("qwen2.5-vl-7b"), "pixels");
        assert_eq!(model_space("google/gemini-3.1-flash-lite"), "norm1000");
        assert_eq!(model_space("qwen3-vlx"), "pixels");
        assert_eq!(model_space("gemma4:26b"), "norm1000");
        assert_eq!(model_space("google/gemma-4-26b-a4b-it"), "norm1000");
        assert_eq!(model_space("gemma3:12b"), "pixels");
    }

    #[test]
    fn coordinates_can_be_set_by_hand() {
        let model = |spec| Model::from_spec(spec, &Env::default()).unwrap();
        assert_eq!(model("ollama:gemma4:26b").coordinate_space(), "norm1000");
        let m = model("ollama:gemma4:26b")
            .with_coordinates("pixels")
            .unwrap();
        assert_eq!(m.coordinate_space(), "pixels");
        let m = model("anthropic:claude-opus-5-5")
            .with_coordinates("auto")
            .unwrap();
        assert_eq!(m.coordinate_space(), "pixels");
        let err = model("openai:gpt-6-luna").with_coordinates("grid").err();
        assert_eq!(
            err.as_deref(),
            Some("unknown coordinate space 'grid'; use auto or one of ('pixels', 'norm1000')")
        );
    }

    #[test]
    fn gemini_thinking_is_the_lowest_each_model_takes() {
        assert_eq!(
            gemini_thinking("gemini-2.5-flash"),
            Some(json!({"thinkingBudget": 0}))
        );
        assert_eq!(
            gemini_thinking("gemini-3-flash"),
            Some(json!({"thinkingLevel": "minimal"}))
        );
        assert_eq!(
            gemini_thinking("gemini-3.8-flash"),
            Some(json!({"thinkingLevel": "low"}))
        );
        assert_eq!(
            gemini_thinking("gemini-4-pro"),
            Some(json!({"thinkingLevel": "low"}))
        );
        assert_eq!(gemini_thinking("gemini-4-flash-live"), None);
        assert_eq!(gemini_thinking("gemini-2.5-pro"), None);
    }

    #[test]
    fn loopback_hosts() {
        for h in [
            "localhost",
            "LOCALHOST.",
            "127.0.0.1",
            "127.9.9.9",
            "[::1]",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_loopback(h), "{h}");
        }
        for h in ["example.com", "192.168.1.5", "", "::2"] {
            assert!(!is_loopback(h), "{h}");
        }
    }
}
