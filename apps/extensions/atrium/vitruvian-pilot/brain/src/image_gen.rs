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

//! Raster companion image generation and model discovery (`pilot-brain image`).
//!
//! Supports cloud and local providers behind one unified CLI and Rust API:
//! - `gemini`: auto-resolves the latest Gemini image model (`gemini-nano-banana-*`
//!   preferred by version, then `gemini-*-image`, falling back to
//!   `gemini-nano-banana-3`) and calls `:generateContent` with `IMAGE` modality.
//! - `openai`: `/images/generations` with `gpt-image-1` transparent PNG defaults.
//! - `openrouter`: `/chat/completions` with `modalities: ["image", "text"]` and
//!   live `/models` filtering by `architecture.output_modalities`.
//! - `ollama`: local `/v1/images/generations` and `/api/tags` + `/api/show`
//!   model discovery preferring pulled image models.
//! - `omlx`: local OpenAI-compatible `/images/generations` with a clear error
//!   when the server does not expose that endpoint yet.
//! - `custom`: user-supplied OpenAI-compatible `--base-url` with optional
//!   `CUSTOM_IMAGE_API_KEY`.
//!
//! Every network endpoint is validated through [`crate::providers::check_base_url`]
//! (refusing cleartext `http://` to non-loopback hosts), bounded by explicit
//! timeouts (90 s generate, 10 s list) and a 25 MB response payload cap, and all
//! errors are scrubbed through [`crate::providers::redact`].

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::providers::http::{Failure, failure_text, host};
use crate::providers::redact::{configured_secrets, error_line, redact_provider_text};
use crate::providers::{Env, check_base_url};

/// Fallback Gemini image model when discovery is unavailable or returns none.
pub const GEMINI_FALLBACK_MODEL: &str = "gemini-nano-banana-3";
/// Default OpenAI image generation model.
pub const OPENAI_DEFAULT_MODEL: &str = "gpt-image-1";
/// Fixed OpenAI image models offered by `image models --provider openai`.
pub const OPENAI_IMAGE_MODELS: &[&str] = &["gpt-image-1", "gpt-image-1-mini"];
/// Default OpenRouter image generation model.
pub const OPENROUTER_DEFAULT_MODEL: &str = "google/gemini-3.1-flash-image";
/// Default local Ollama v1 API base URL (loopback IPv4 avoids IPv6 resolution lag).
pub const OLLAMA_DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434/v1";
/// Default local oMLX v1 API base URL when `~/.omlx/settings.json` is absent.
pub const OMLX_DEFAULT_BASE_URL: &str = "http://127.0.0.1:8000/v1";

/// Explicit HTTP connect timeout.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Explicit HTTP read/write timeout for image generation and image downloads.
const GENERATE_TIMEOUT: Duration = Duration::from_secs(90);
/// Explicit HTTP read/write timeout for model listing.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);
/// Maximum accepted HTTP response payload (25 MB).
pub const MAX_RESPONSE_BYTES: usize = 25 * 1024 * 1024;
/// Maximum error body bytes read for diagnostics.
const MAX_ERROR_BODY_BYTES: usize = 1 << 20;
/// Maximum models returned in a model list (Atrium picker cap).
const MAX_LISTED_MODELS: usize = 60;
/// Maximum Gemini `/models` pages followed during discovery.
const MAX_GEMINI_PAGES: usize = 5;
/// Maximum validated redirects followed when downloading a returned image URL.
const MAX_IMAGE_REDIRECTS: usize = 3;

/// CLI usage text for `pilot-brain image`.
pub const IMAGE_USAGE: &str = "\
usage: pilot-brain image models --provider <gemini|ollama|omlx|openrouter|openai|custom> [--base-url <url>]
       pilot-brain image generate --provider <gemini|openai|openrouter|ollama|omlx|custom> [--model <id>] [--base-url <url>] --prompt <text> --out <path>";

/// Supported image generation providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageProvider {
    Gemini,
    OpenAI,
    OpenRouter,
    Ollama,
    Omlx,
    Custom,
}

impl ImageProvider {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_lowercase().as_str() {
            "gemini" | "google" => Ok(Self::Gemini),
            "openai" => Ok(Self::OpenAI),
            "openrouter" => Ok(Self::OpenRouter),
            "ollama" => Ok(Self::Ollama),
            "omlx" => Ok(Self::Omlx),
            "custom" => Ok(Self::Custom),
            other => Err(format!(
                "unknown image provider {}; use gemini, openai, openrouter, ollama, omlx, or custom",
                freefall_pycompat::text::repr(other)
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::OpenAI => "openai",
            Self::OpenRouter => "openrouter",
            Self::Ollama => "ollama",
            Self::Omlx => "omlx",
            Self::Custom => "custom",
        }
    }
}

/// JSON contract printed by `pilot-brain image models`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelList {
    pub models: Vec<String>,
    pub default: String,
    pub problem: Option<String>,
}

/// Parameters for `list_models`.
#[derive(Debug, Clone, Default)]
pub struct ListModelsRequest {
    pub provider: String,
    pub base_url: Option<String>,
}

/// Parameters for `generate_image`.
#[derive(Debug, Clone)]
pub struct GenerateRequest {
    pub provider: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub prompt: String,
}

/// Generated raw image bytes and metadata before writing to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedImage {
    pub model: String,
    pub bytes: Vec<u8>,
    pub has_alpha_hint: bool,
}

/// JSON contract printed by `pilot-brain image generate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerateOutput {
    pub model: String,
    pub has_alpha_hint: bool,
}

/// Outcome of `run_cli` (testable without calling `std::process::exit`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl CliOutput {
    fn ok(stdout: String) -> Self {
        Self {
            code: 0,
            stdout,
            stderr: String::new(),
        }
    }

    fn err(code: i32, stderr: String) -> Self {
        Self {
            code,
            stdout: String::new(),
            stderr,
        }
    }
}

/// Runs `pilot-brain image ...` with `args` (everything after `"image"`).
pub fn run_cli(args: &[String], env: &Env) -> CliOutput {
    let Some(sub) = args.first().map(String::as_str) else {
        return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
    };
    if sub == "--help" || sub == "-h" {
        return CliOutput::ok(format!("{IMAGE_USAGE}\n"));
    }
    match sub {
        "models" => run_models_cli(&args[1..], env),
        "generate" => run_generate_cli(&args[1..], env),
        _ => CliOutput::err(2, format!("{IMAGE_USAGE}\n")),
    }
}

fn run_models_cli(args: &[String], env: &Env) -> CliOutput {
    let mut provider: Option<String> = None;
    let mut base_url: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => return CliOutput::ok(format!("{IMAGE_USAGE}\n")),
            "--provider" => {
                let Some(v) = args.get(i + 1) else {
                    return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
                };
                provider = Some(v.clone());
                i += 2;
            }
            "--base-url" => {
                let Some(v) = args.get(i + 1) else {
                    return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
                };
                base_url = Some(v.clone());
                i += 2;
            }
            _ => return CliOutput::err(2, format!("{IMAGE_USAGE}\n")),
        }
    }
    let Some(provider) = provider.filter(|p| !p.trim().is_empty()) else {
        return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
    };
    match list_models(&ListModelsRequest { provider, base_url }, env) {
        Ok(list) => {
            let json = serde_json::to_string(&list).expect("ModelList always serializes");
            CliOutput::ok(format!("{json}\n"))
        }
        Err(e) => CliOutput::err(2, format!("{e}\n")),
    }
}

fn run_generate_cli(args: &[String], env: &Env) -> CliOutput {
    let mut provider: Option<String> = None;
    let mut model: Option<String> = None;
    let mut base_url: Option<String> = None;
    let mut prompt: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => return CliOutput::ok(format!("{IMAGE_USAGE}\n")),
            "--provider" => {
                let Some(v) = args.get(i + 1) else {
                    return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
                };
                provider = Some(v.clone());
                i += 2;
            }
            "--model" => {
                let Some(v) = args.get(i + 1) else {
                    return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
                };
                model = Some(v.clone());
                i += 2;
            }
            "--base-url" => {
                let Some(v) = args.get(i + 1) else {
                    return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
                };
                base_url = Some(v.clone());
                i += 2;
            }
            "--prompt" => {
                let Some(v) = args.get(i + 1) else {
                    return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
                };
                prompt = Some(v.clone());
                i += 2;
            }
            "--out" => {
                let Some(v) = args.get(i + 1) else {
                    return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
                };
                out = Some(PathBuf::from(v));
                i += 2;
            }
            _ => return CliOutput::err(2, format!("{IMAGE_USAGE}\n")),
        }
    }
    let (Some(provider), Some(prompt), Some(out)) = (
        provider.filter(|p| !p.trim().is_empty()),
        prompt.filter(|p| !p.trim().is_empty()),
        out.filter(|p| !p.as_os_str().is_empty()),
    ) else {
        return CliOutput::err(2, format!("{IMAGE_USAGE}\n"));
    };
    let req = GenerateRequest {
        provider,
        model,
        base_url,
        prompt,
    };
    match generate_to_file(&req, &out, env) {
        Ok(meta) => {
            let json = serde_json::to_string(&meta).expect("GenerateOutput always serializes");
            CliOutput::ok(format!("{json}\n"))
        }
        Err(e) => CliOutput::err(1, format!("{e}\n")),
    }
}

/// Generates an image and writes its raw PNG/JPEG bytes to `out_path`.
pub fn generate_to_file(
    req: &GenerateRequest,
    out_path: &Path,
    env: &Env,
) -> Result<GenerateOutput, String> {
    let generated = generate_image(req, env)?;
    write_atomic(out_path, &generated.bytes)?;
    Ok(GenerateOutput {
        model: generated.model,
        has_alpha_hint: generated.has_alpha_hint,
    })
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create output directory: {e}"))?;
    }
    let tmp = temp_path_for(path);
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not write image file: {e}"));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not save image file: {e}"));
    }
    Ok(())
}

fn temp_path_for(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "image".into());
    name.push(format!(".tmp.{}", std::process::id()));
    path.with_file_name(name)
}

/// Discovers available image models for `req.provider`.
///
/// Invalid provider names return `Err`. Runtime/config/network issues return
/// `Ok(ModelList { models: [], default: ..., problem: Some(...) })` with all
/// secrets scrubbed from `problem`.
pub fn list_models(req: &ListModelsRequest, env: &Env) -> Result<ModelList, String> {
    let provider = ImageProvider::parse(&req.provider)?;
    let mut secrets = env_secrets(env);
    let cleartext_ok = allow_cleartext(env);
    let client = ImageHttp::new(LIST_TIMEOUT);

    let list = match provider {
        ImageProvider::Gemini => list_gemini_models(
            &client,
            req.base_url.as_deref(),
            env,
            &secrets,
            cleartext_ok,
        ),
        ImageProvider::OpenAI => ModelList {
            models: OPENAI_IMAGE_MODELS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            default: OPENAI_DEFAULT_MODEL.to_string(),
            problem: None,
        },
        ImageProvider::OpenRouter => list_openrouter_models(
            &client,
            req.base_url.as_deref(),
            env,
            &secrets,
            cleartext_ok,
        ),
        ImageProvider::Ollama => list_ollama_models(
            &client,
            req.base_url.as_deref(),
            env,
            &secrets,
            cleartext_ok,
        ),
        ImageProvider::Omlx => list_omlx_models(
            &client,
            req.base_url.as_deref(),
            env,
            &mut secrets,
            cleartext_ok,
        ),
        ImageProvider::Custom => list_custom_models(
            &client,
            req.base_url.as_deref(),
            env,
            &secrets,
            cleartext_ok,
        ),
    };
    Ok(list)
}

/// Generates an image for `req`, returning the resolved model ID, raw bytes,
/// and alpha hint. Every error is scrubbed against all configured secrets.
pub fn generate_image(req: &GenerateRequest, env: &Env) -> Result<GeneratedImage, String> {
    let provider = ImageProvider::parse(&req.provider)?;
    let mut secrets = env_secrets(env);
    let cleartext_ok = allow_cleartext(env);
    let gen_client = ImageHttp::new(GENERATE_TIMEOUT);
    let list_client = ImageHttp::new(LIST_TIMEOUT);

    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err("image generation prompt cannot be empty".into());
    }

    let result = match provider {
        ImageProvider::Gemini => generate_gemini(
            &gen_client,
            &list_client,
            req.model.as_deref(),
            req.base_url.as_deref(),
            prompt,
            env,
            &secrets,
            cleartext_ok,
        ),
        ImageProvider::OpenAI => generate_openai(
            &gen_client,
            req.model.as_deref(),
            req.base_url.as_deref(),
            prompt,
            env,
            &secrets,
            cleartext_ok,
        ),
        ImageProvider::OpenRouter => generate_openrouter(
            &gen_client,
            req.model.as_deref(),
            req.base_url.as_deref(),
            prompt,
            env,
            &secrets,
            cleartext_ok,
        ),
        ImageProvider::Ollama => generate_ollama(
            &gen_client,
            &list_client,
            req.model.as_deref(),
            req.base_url.as_deref(),
            prompt,
            env,
            &secrets,
            cleartext_ok,
        ),
        ImageProvider::Omlx => generate_omlx(
            &gen_client,
            &list_client,
            req.model.as_deref(),
            req.base_url.as_deref(),
            prompt,
            env,
            &mut secrets,
            cleartext_ok,
        ),
        ImageProvider::Custom => generate_custom(
            &gen_client,
            req.model.as_deref(),
            req.base_url.as_deref(),
            prompt,
            env,
            &secrets,
            cleartext_ok,
        ),
    };
    result.map_err(|e| scrub_error(&e, &secrets))
}

// ── Shared HTTP & Security Helpers ──────────────────────────────────────────

struct ImageHttp {
    agent: ureq::Agent,
}

enum BytesOrRedirect {
    Body(Vec<u8>, Option<String>),
    Redirect(u16, Option<String>),
}

impl ImageHttp {
    fn new(timeout: Duration) -> Self {
        Self {
            agent: ureq::AgentBuilder::new()
                .redirects(0)
                .timeout_connect(CONNECT_TIMEOUT)
                .timeout_read(timeout)
                .timeout_write(timeout)
                .user_agent(crate::session::BRAIN)
                .build(),
        }
    }

    fn get_bytes(
        &self,
        url: &str,
        headers: &[(&str, String)],
    ) -> Result<(Vec<u8>, Option<String>), Failure> {
        let mut req = self.agent.get(url);
        for (name, value) in headers {
            req = req.set(name, value);
        }
        finish_response(req.call())
    }

    fn get_bytes_or_redirect(&self, url: &str) -> Result<BytesOrRedirect, Failure> {
        match self.agent.get(url).call() {
            Ok(resp) => {
                let status = resp.status();
                if (300..400).contains(&status) {
                    let location = resp.header("location").map(str::to_string);
                    return Ok(BytesOrRedirect::Redirect(status, location));
                }
                let content_type = resp.header("content-type").map(str::to_string);
                let bytes = read_capped(resp.into_reader(), MAX_RESPONSE_BYTES)
                    .map_err(Failure::Transport)?;
                Ok(BytesOrRedirect::Body(bytes, content_type))
            }
            Err(ureq::Error::Status(code, resp)) => Err(read_error_status(code, resp)),
            Err(ureq::Error::Transport(t)) => Err(Failure::Transport(t.to_string())),
        }
    }

    fn get_json(&self, url: &str, headers: &[(&str, String)]) -> Result<Value, Failure> {
        let (bytes, _) = self.get_bytes(url, headers)?;
        serde_json::from_slice(&bytes).map_err(|_| {
            Failure::Transport(format!("{} sent a reply that is not valid JSON", host(url)))
        })
    }

    fn post_json(
        &self,
        url: &str,
        headers: &[(&str, String)],
        body: &Value,
    ) -> Result<Value, Failure> {
        let mut req = self.agent.post(url);
        for (name, value) in headers {
            req = req.set(name, value);
        }
        let text = serde_json::to_string(body).expect("JSON always serializes");
        let (bytes, _) = finish_response(req.send_string(&text))?;
        serde_json::from_slice(&bytes).map_err(|_| {
            Failure::Transport(format!("{} sent a reply that is not valid JSON", host(url)))
        })
    }
}

fn read_error_status(code: u16, resp: ureq::Response) -> Failure {
    let mut body = Vec::new();
    let _ = resp
        .into_reader()
        .take(MAX_ERROR_BODY_BYTES as u64)
        .read_to_end(&mut body);
    Failure::Status(code, body)
}

fn finish_response(
    result: Result<ureq::Response, ureq::Error>,
) -> Result<(Vec<u8>, Option<String>), Failure> {
    match result {
        Ok(resp) => {
            let status = resp.status();
            if (300..400).contains(&status) {
                return Err(Failure::Status(
                    status,
                    format!("unexpected HTTP redirect ({status}) refused").into_bytes(),
                ));
            }
            let content_type = resp.header("content-type").map(str::to_string);
            let bytes =
                read_capped(resp.into_reader(), MAX_RESPONSE_BYTES).map_err(Failure::Transport)?;
            Ok((bytes, content_type))
        }
        Err(ureq::Error::Status(code, resp)) => Err(read_error_status(code, resp)),
        Err(ureq::Error::Transport(t)) => Err(Failure::Transport(t.to_string())),
    }
}

fn read_capped(mut reader: impl Read, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let limit = max_bytes.saturating_add(1) as u64;
    reader
        .by_ref()
        .take(limit)
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed reading response body: {e}"))?;
    if buf.len() > max_bytes {
        return Err(format!(
            "response exceeded maximum allowed size of {} MB",
            max_bytes / (1024 * 1024)
        ));
    }
    Ok(buf)
}

fn env_get<'a>(env: &'a Env, key: &str) -> Option<&'a str> {
    env.0
        .get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

fn allow_cleartext(env: &Env) -> bool {
    env_get(env, "FREEFALL_ALLOW_CLEARTEXT_BASE_URL") == Some("1")
}

fn env_secrets(env: &Env) -> Vec<String> {
    configured_secrets(env.0.iter().map(|(k, v)| (k.as_str(), v.as_str())))
}

fn add_secret(secrets: &mut Vec<String>, value: &str) {
    if value.chars().count() < 8 {
        return;
    }
    if !secrets.iter().any(|s| s == value) {
        secrets.push(value.to_string());
        secrets.sort_by_key(|v| std::cmp::Reverse(v.chars().count()));
    }
}

fn scrub_error(message: &str, secrets: &[String]) -> String {
    let provider_scrubbed = redact_provider_text(message, secrets);
    error_line(&provider_scrubbed, secrets, 300)
}

fn format_failure(failure: Failure, url: &str, secrets: &[String]) -> String {
    scrub_error(&failure_text(failure, url, secrets, 240, true), secrets)
}

fn resolve_base_url(
    vendor: &str,
    override_url: Option<&str>,
    env: &Env,
    env_var: Option<&str>,
    default_url: Option<&str>,
    cleartext_ok: bool,
) -> Result<String, String> {
    let raw = override_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| env_var.and_then(|k| env_get(env, k)))
        .or(default_url)
        .unwrap_or("");
    let url = raw.trim_end_matches('/').to_string();
    if url.is_empty() {
        return Err(format!("no base URL configured for {vendor}"));
    }
    check_base_url(vendor, &url, cleartext_ok)?;
    Ok(url)
}

fn is_auto_model(model: Option<&str>) -> bool {
    match model.map(str::trim) {
        None | Some("") => true,
        Some(m) => m.eq_ignore_ascii_case("auto"),
    }
}

// ── Image Decoding & Alpha Hint ─────────────────────────────────────────────

fn decode_base64_payload(raw: &str) -> Result<(Vec<u8>, Option<String>), String> {
    let trimmed = raw.trim();
    let (mime, b64_part) = if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "data:") {
        let Some((header, payload)) = rest.split_once(',') else {
            return Err("invalid data URL in image response".into());
        };
        if !header.to_ascii_lowercase().contains(";base64") {
            return Err("image data URL is not base64-encoded".into());
        }
        let mime = header
            .split(';')
            .next()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_string);
        (mime, payload)
    } else {
        (None, trimmed)
    };
    let compact: String = b64_part
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    if compact.is_empty() {
        return Err("image response contained empty base64 data".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&compact)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(&compact))
        .map_err(|_| "image response contained invalid base64 data".to_string())?;
    if bytes.is_empty() {
        return Err("decoded image payload was empty".into());
    }
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(format!(
            "decoded image exceeded maximum allowed size of {} MB",
            MAX_RESPONSE_BYTES / (1024 * 1024)
        ));
    }
    Ok((bytes, mime))
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

/// Determines whether generated bytes likely carry an alpha channel.
///
/// Inspects PNG `IHDR` color type / `tRNS`, JPEG magic, and WebP `VP8X`/`ALPH`
/// headers directly when present; falls back to `provider_alpha_expected` for
/// opaque/synthetic formats.
pub fn detect_alpha_hint(
    bytes: &[u8],
    mime_hint: Option<&str>,
    provider_alpha_expected: bool,
) -> bool {
    // JPEG never carries an alpha channel.
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return false;
    }
    // PNG: 8-byte signature + IHDR chunk; color type at offset 25.
    const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() >= 26 && &bytes[..8] == PNG_MAGIC && &bytes[12..16] == b"IHDR" {
        let color_type = bytes[25];
        // 4 = grayscale + alpha, 6 = RGBA.
        if color_type == 4 || color_type == 6 {
            return true;
        }
        // Check for a tRNS transparency chunk.
        return png_has_trns_chunk(bytes);
    }
    // WebP: RIFF....WEBP
    if bytes.len() >= 21 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        if &bytes[12..16] == b"VP8X" {
            // Byte 20 bit 4 (0x10) indicates alpha chunk present.
            return (bytes[20] & 0x10) != 0;
        }
        return false;
    }
    provider_alpha_expected
        && mime_hint.is_none_or(|m| {
            let lower = m.to_ascii_lowercase();
            lower.contains("png") || lower.contains("webp")
        })
}

fn png_has_trns_chunk(bytes: &[u8]) -> bool {
    let mut offset = 8;
    while offset + 12 <= bytes.len() {
        let len = u32::from_be_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]) as usize;
        let chunk_type = &bytes[offset + 4..offset + 8];
        if chunk_type == b"tRNS" {
            return true;
        }
        if chunk_type == b"IDAT" || chunk_type == b"IEND" {
            return false;
        }
        let Some(next) = offset.checked_add(12).and_then(|n| n.checked_add(len)) else {
            return false;
        };
        offset = next;
    }
    false
}

/// Fetches image bytes from a remote URL after verifying `check_base_url`
/// on every hop (cleartext `http://` to non-loopback hosts is always refused,
/// and no API key headers are ever forwarded to the download target).
fn fetch_image_url(
    client: &ImageHttp,
    vendor: &str,
    url: &str,
    secrets: &[String],
) -> Result<(Vec<u8>, Option<String>), String> {
    let trimmed = url.trim();
    if strip_prefix_ignore_ascii_case(trimmed, "data:").is_some() {
        return decode_base64_payload(trimmed);
    }
    let mut current = trimmed.to_string();
    for hop in 0..=MAX_IMAGE_REDIRECTS {
        check_base_url(vendor, &current, false)?;
        match client
            .get_bytes_or_redirect(&current)
            .map_err(|f| format_failure(f, &current, secrets))?
        {
            BytesOrRedirect::Body(bytes, content_type) => {
                if bytes.is_empty() {
                    return Err(format!("{} returned an empty image body", host(&current)));
                }
                return Ok((bytes, content_type));
            }
            BytesOrRedirect::Redirect(code, location) => {
                if !matches!(code, 301 | 302 | 303 | 307 | 308) {
                    return Err(format!(
                        "HTTP {code} from {}: unexpected redirect",
                        host(&current)
                    ));
                }
                if hop == MAX_IMAGE_REDIRECTS {
                    return Err(format!(
                        "too many redirects downloading image from {}",
                        host(&current)
                    ));
                }
                let Some(loc) = location.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                    return Err(format!(
                        "HTTP {code} from {}: redirect missing Location header",
                        host(&current)
                    ));
                };
                current = resolve_redirect_target(&current, loc)?;
            }
        }
    }
    Err(format!(
        "too many redirects downloading image from {}",
        host(trimmed)
    ))
}

fn resolve_redirect_target(current: &str, location: &str) -> Result<String, String> {
    if location.starts_with("//") {
        let Some((scheme, _)) = current.split_once("://") else {
            return Err("invalid redirect URL".into());
        };
        return Ok(format!("{scheme}:{location}"));
    }
    if location.starts_with('/') {
        let Some((scheme, rest)) = current.split_once("://") else {
            return Err("invalid redirect URL".into());
        };
        let netloc = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
        return Ok(format!("{scheme}://{netloc}{location}"));
    }
    Ok(location.to_string())
}

fn extract_openai_style_image(
    client: &ImageHttp,
    vendor: &str,
    resp: &Value,
    secrets: &[String],
) -> Result<(Vec<u8>, Option<String>), String> {
    if let Some(err) = resp.get("error") {
        let raw = serde_json::to_vec(&json!({"error": err})).unwrap_or_default();
        let msg = crate::providers::http::safe_error_text(&raw, 200, secrets);
        return Err(format!("{vendor} image error: {msg}"));
    }
    let Some(first) = resp
        .get("data")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
    else {
        return Err(format!("{vendor} returned no image data"));
    };
    if let Some(b64) = first.get("b64_json").and_then(Value::as_str)
        && !b64.trim().is_empty()
    {
        return decode_base64_payload(b64);
    }
    if let Some(url) = first.get("url").and_then(Value::as_str)
        && !url.trim().is_empty()
    {
        return fetch_image_url(client, vendor, url, secrets);
    }
    Err(format!(
        "{vendor} response contained neither b64_json nor url image data"
    ))
}

// ── Gemini ──────────────────────────────────────────────────────────────────

/// Ranks Gemini `generateContent` image models highest-priority first.
///
/// Priority:
/// 1. `gemini-nano-banana-*` ranked by semantic version (e.g. `3` > `2.1`),
///    preferring GA over `-preview`/`-exp` at the same version.
/// 2. `gemini-*-image*` ranked by version, GA over preview/exp.
pub fn rank_gemini_image_models<I, S>(names: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut ranked: Vec<((u8, (u32, u32, u32), u8, u8), String)> = Vec::new();
    for raw in names {
        let id = raw.as_ref().trim();
        let id = id.strip_prefix("models/").unwrap_or(id);
        if let Some(key) = gemini_image_rank_key(id) {
            ranked.push((key, id.to_string()));
        }
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut out = Vec::new();
    for (_, id) in ranked {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn gemini_image_rank_key(id: &str) -> Option<(u8, (u32, u32, u32), u8, u8)> {
    let lower = id.to_ascii_lowercase();
    let (tier, rest) = if let Some(rest) = lower.strip_prefix("gemini-nano-banana") {
        if rest.is_empty() || rest.starts_with(['-', '.']) {
            (2u8, rest.trim_start_matches(['-', '.']))
        } else {
            return None;
        }
    } else if lower.starts_with("gemini-") && contains_image_token(&lower) {
        (1u8, &lower["gemini-".len()..])
    } else {
        return None;
    };

    let version = parse_model_version(rest);
    let stability = if lower.contains("-exp") || lower.contains("experimental") {
        0u8
    } else if lower.contains("preview") {
        1u8
    } else {
        2u8
    };
    let variant = if lower.contains("lite") || lower.contains("mini") {
        0u8
    } else if lower.contains("flash") {
        1u8
    } else if lower.contains("pro") {
        2u8
    } else {
        3u8
    };
    Some((tier, version, stability, variant))
}

fn contains_image_token(lower: &str) -> bool {
    lower
        .split(['-', '_', '.'])
        .any(|seg| seg == "image" || seg == "images")
}

fn parse_model_version(rest: &str) -> (u32, u32, u32) {
    for seg in rest.split('-') {
        if let Some(ver) = parse_dotted_version(seg) {
            return ver;
        }
    }
    (0, 0, 0)
}

fn parse_dotted_version(seg: &str) -> Option<(u32, u32, u32)> {
    let seg = seg.strip_prefix('v').unwrap_or(seg);
    if seg.is_empty() {
        return None;
    }
    let parts: Vec<&str> = seg.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut nums = [0u32; 3];
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let n = part.parse::<u32>().ok()?;
        // Ignore 4-digit year / date revision tokens like 2026.
        if idx == 0 && n >= 1000 {
            return None;
        }
        nums[idx] = n;
    }
    Some((nums[0], nums[1], nums[2]))
}

fn parse_gemini_models_page(json: &Value) -> (Vec<String>, Option<String>) {
    let mut names = Vec::new();
    for item in json
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        if let Some(methods) = item
            .get("supportedGenerationMethods")
            .and_then(Value::as_array)
            && !methods.is_empty()
            && !methods
                .iter()
                .any(|m| m.as_str() == Some("generateContent"))
        {
            continue;
        }
        names.push(name.to_string());
    }
    let next_page = json
        .get("nextPageToken")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    (names, next_page)
}

fn fetch_gemini_image_models(
    client: &ImageHttp,
    base: &str,
    key: &str,
    secrets: &[String],
) -> Result<Vec<String>, String> {
    let headers = [("x-goog-api-key", key.to_string())];
    let mut all_names = Vec::new();
    let mut page_token: Option<String> = None;

    for _ in 0..MAX_GEMINI_PAGES {
        let url = match &page_token {
            Some(token) => format!("{base}/models?pageToken={}", url_encode_query(token)),
            None => format!("{base}/models"),
        };
        let body = client
            .get_json(&url, &headers)
            .map_err(|f| format_failure(f, &url, secrets))?;
        let (names, next) = parse_gemini_models_page(&body);
        all_names.extend(names);
        if next.is_none() {
            break;
        }
        page_token = next;
    }
    let mut ranked = rank_gemini_image_models(all_names);
    ranked.truncate(MAX_LISTED_MODELS);
    Ok(ranked)
}

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn list_gemini_models(
    client: &ImageHttp,
    base_url: Option<&str>,
    env: &Env,
    secrets: &[String],
    cleartext_ok: bool,
) -> ModelList {
    let base = match resolve_base_url(
        "gemini",
        base_url,
        env,
        Some("FREEFALL_GEMINI_BASE_URL"),
        Some("https://generativelanguage.googleapis.com/v1beta"),
        cleartext_ok,
    ) {
        Ok(b) => b,
        Err(e) => {
            return ModelList {
                models: vec![],
                default: GEMINI_FALLBACK_MODEL.to_string(),
                problem: Some(scrub_error(&e, secrets)),
            };
        }
    };
    let Some(key) = env.api_key("gemini") else {
        return ModelList {
            models: vec![],
            default: GEMINI_FALLBACK_MODEL.to_string(),
            problem: Some("no Gemini API key (set GEMINI_API_KEY)".into()),
        };
    };
    match fetch_gemini_image_models(client, &base, &key, secrets) {
        Ok(models) => {
            let default = models
                .first()
                .cloned()
                .unwrap_or_else(|| GEMINI_FALLBACK_MODEL.to_string());
            ModelList {
                models,
                default,
                problem: None,
            }
        }
        Err(e) => ModelList {
            models: vec![],
            default: GEMINI_FALLBACK_MODEL.to_string(),
            problem: Some(scrub_error(&e, secrets)),
        },
    }
}

fn validate_gemini_model_id(model: &str) -> Result<String, String> {
    let trimmed = model.trim();
    let id = trimmed.strip_prefix("models/").unwrap_or(trimmed);
    if id.is_empty()
        || id.contains("..")
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(format!(
            "invalid Gemini model id {}",
            freefall_pycompat::text::repr(model)
        ));
    }
    Ok(id.to_string())
}

#[allow(clippy::too_many_arguments)]
fn generate_gemini(
    gen_client: &ImageHttp,
    list_client: &ImageHttp,
    requested_model: Option<&str>,
    base_url: Option<&str>,
    prompt: &str,
    env: &Env,
    secrets: &[String],
    cleartext_ok: bool,
) -> Result<GeneratedImage, String> {
    let base = resolve_base_url(
        "gemini",
        base_url,
        env,
        Some("FREEFALL_GEMINI_BASE_URL"),
        Some("https://generativelanguage.googleapis.com/v1beta"),
        cleartext_ok,
    )?;
    let key = env
        .api_key("gemini")
        .ok_or_else(|| "no Gemini API key (set GEMINI_API_KEY)".to_string())?;

    let model = if is_auto_model(requested_model) {
        fetch_gemini_image_models(list_client, &base, &key, secrets)
            .ok()
            .and_then(|models| models.into_iter().next())
            .unwrap_or_else(|| GEMINI_FALLBACK_MODEL.to_string())
    } else {
        validate_gemini_model_id(requested_model.unwrap_or(""))?
    };

    let url = format!("{base}/models/{model}:generateContent");
    let headers = [
        ("x-goog-api-key", key),
        ("content-type", "application/json".to_string()),
    ];
    let body = json!({
        "contents": [{
            "role": "user",
            "parts": [{"text": prompt}]
        }],
        "generationConfig": {
            "responseModalities": ["IMAGE"]
        }
    });
    let resp = gen_client
        .post_json(&url, &headers, &body)
        .map_err(|f| format_failure(f, &url, secrets))?;

    if let Some(err) = resp.get("error") {
        let raw = serde_json::to_vec(&json!({"error": err})).unwrap_or_default();
        let msg = crate::providers::http::safe_error_text(&raw, 200, secrets);
        return Err(format!("Gemini error: {msg}"));
    }

    let (bytes, mime) = extract_gemini_inline_image(&resp)?;
    let expected_alpha = model.to_ascii_lowercase().starts_with("gemini-nano-banana");
    let has_alpha_hint = detect_alpha_hint(&bytes, mime.as_deref(), expected_alpha);
    Ok(GeneratedImage {
        model,
        bytes,
        has_alpha_hint,
    })
}

fn extract_gemini_inline_image(resp: &Value) -> Result<(Vec<u8>, Option<String>), String> {
    let mut fallback_thought: Option<(String, Option<String>)> = None;
    let mut text_note: Option<String> = None;

    for cand in resp
        .get("candidates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for part in cand
            .get("content")
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let is_thought = part.get("thought").and_then(Value::as_bool) == Some(true);
            let inline = part.get("inlineData").or_else(|| part.get("inline_data"));
            if let Some(inline) = inline
                && let Some(data) = inline.get("data").and_then(Value::as_str)
                && !data.trim().is_empty()
            {
                let mime = inline
                    .get("mimeType")
                    .or_else(|| inline.get("mime_type"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if !is_thought {
                    let (bytes, data_mime) = decode_base64_payload(data)?;
                    return Ok((bytes, mime.or(data_mime)));
                }
                fallback_thought = Some((data.to_string(), mime));
            }
            if !is_thought
                && text_note.is_none()
                && let Some(t) = part.get("text").and_then(Value::as_str)
                && !t.trim().is_empty()
            {
                text_note = Some(t.trim().to_string());
            }
        }
    }

    if let Some((data, mime)) = fallback_thought {
        let (bytes, data_mime) = decode_base64_payload(&data)?;
        return Ok((bytes, mime.or(data_mime)));
    }
    if let Some(reason) = resp
        .get("promptFeedback")
        .and_then(|f| f.get("blockReason"))
        .and_then(Value::as_str)
    {
        return Err(format!("Gemini blocked image generation ({reason})"));
    }
    if let Some(note) = text_note {
        return Err(format!("Gemini returned no image: {note}"));
    }
    Err("Gemini response contained no image data".into())
}

// ── OpenAI ──────────────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn generate_openai(
    client: &ImageHttp,
    requested_model: Option<&str>,
    base_url: Option<&str>,
    prompt: &str,
    env: &Env,
    secrets: &[String],
    cleartext_ok: bool,
) -> Result<GeneratedImage, String> {
    let base = resolve_base_url(
        "openai",
        base_url,
        env,
        Some("FREEFALL_OPENAI_BASE_URL"),
        Some("https://api.openai.com/v1"),
        cleartext_ok,
    )?;
    let key = env
        .api_key("openai")
        .ok_or_else(|| "no OpenAI API key (set OPENAI_API_KEY)".to_string())?;
    let model = if is_auto_model(requested_model) {
        OPENAI_DEFAULT_MODEL.to_string()
    } else {
        requested_model.unwrap_or("").trim().to_string()
    };

    let url = format!("{base}/images/generations");
    let headers = [
        ("authorization", format!("Bearer {key}")),
        ("content-type", "application/json".to_string()),
    ];
    let body = json!({
        "model": model,
        "prompt": prompt,
        "n": 1,
        "size": "1024x1024",
        "background": "transparent",
        "output_format": "png"
    });
    let resp = client
        .post_json(&url, &headers, &body)
        .map_err(|f| format_failure(f, &url, secrets))?;
    let (bytes, mime) = extract_openai_style_image(client, "openai", &resp, secrets)?;
    let has_alpha_hint = detect_alpha_hint(&bytes, mime.as_deref(), true);
    Ok(GeneratedImage {
        model,
        bytes,
        has_alpha_hint,
    })
}

// ── OpenRouter ──────────────────────────────────────────────────────────────

fn list_openrouter_models(
    client: &ImageHttp,
    base_url: Option<&str>,
    env: &Env,
    secrets: &[String],
    cleartext_ok: bool,
) -> ModelList {
    let base = match resolve_base_url(
        "openrouter",
        base_url,
        env,
        Some("FREEFALL_OPENROUTER_BASE_URL"),
        Some("https://openrouter.ai/api/v1"),
        cleartext_ok,
    ) {
        Ok(b) => b,
        Err(e) => {
            return ModelList {
                models: vec![],
                default: OPENROUTER_DEFAULT_MODEL.to_string(),
                problem: Some(scrub_error(&e, secrets)),
            };
        }
    };
    let mut headers = vec![("x-title", "Vitruvian Pilot".to_string())];
    if let Some(key) = env.api_key("openrouter") {
        headers.push(("authorization", format!("Bearer {key}")));
    }
    let url = format!("{base}/models");
    match client.get_json(&url, &headers) {
        Ok(body) => {
            let models = parse_openrouter_image_models(&body);
            let default = if models.iter().any(|m| m == OPENROUTER_DEFAULT_MODEL) {
                OPENROUTER_DEFAULT_MODEL.to_string()
            } else {
                models
                    .first()
                    .cloned()
                    .unwrap_or_else(|| OPENROUTER_DEFAULT_MODEL.to_string())
            };
            let problem = models
                .is_empty()
                .then(|| "no image generation models found on OpenRouter".to_string());
            ModelList {
                models,
                default,
                problem,
            }
        }
        Err(f) => ModelList {
            models: vec![],
            default: OPENROUTER_DEFAULT_MODEL.to_string(),
            problem: Some(format_failure(f, &url, secrets)),
        },
    }
}

fn parse_openrouter_image_models(json: &Value) -> Vec<String> {
    let mut found = Vec::new();
    for item in json
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 128)
        else {
            continue;
        };
        let outputs_image = item
            .get("architecture")
            .and_then(|a| a.get("output_modalities"))
            .and_then(Value::as_array)
            .is_some_and(|mods| {
                mods.iter()
                    .any(|m| m.as_str().is_some_and(|s| s.eq_ignore_ascii_case("image")))
            });
        if outputs_image && !found.iter().any(|existing| existing == id) {
            found.push(id.to_string());
        }
    }
    // Keep the recommended default first when present.
    if let Some(pos) = found.iter().position(|m| m == OPENROUTER_DEFAULT_MODEL) {
        let def = found.remove(pos);
        found.insert(0, def);
    }
    found.truncate(MAX_LISTED_MODELS);
    found
}

#[allow(clippy::too_many_arguments)]
fn generate_openrouter(
    client: &ImageHttp,
    requested_model: Option<&str>,
    base_url: Option<&str>,
    prompt: &str,
    env: &Env,
    secrets: &[String],
    cleartext_ok: bool,
) -> Result<GeneratedImage, String> {
    let base = resolve_base_url(
        "openrouter",
        base_url,
        env,
        Some("FREEFALL_OPENROUTER_BASE_URL"),
        Some("https://openrouter.ai/api/v1"),
        cleartext_ok,
    )?;
    let key = env
        .api_key("openrouter")
        .ok_or_else(|| "no OpenRouter API key (set OPENROUTER_API_KEY)".to_string())?;
    let model = if is_auto_model(requested_model) {
        OPENROUTER_DEFAULT_MODEL.to_string()
    } else {
        requested_model.unwrap_or("").trim().to_string()
    };

    let url = format!("{base}/chat/completions");
    let headers = [
        ("authorization", format!("Bearer {key}")),
        ("content-type", "application/json".to_string()),
        ("x-title", "Vitruvian Pilot".to_string()),
    ];
    let body = json!({
        "model": model,
        "messages": [{"role": "user", "content": prompt}],
        "modalities": ["image", "text"]
    });
    let resp = client
        .post_json(&url, &headers, &body)
        .map_err(|f| format_failure(f, &url, secrets))?;
    let (bytes, mime) = extract_openrouter_image(client, &resp, secrets)?;
    let has_alpha_hint = detect_alpha_hint(&bytes, mime.as_deref(), false);
    Ok(GeneratedImage {
        model,
        bytes,
        has_alpha_hint,
    })
}

fn extract_openrouter_image(
    client: &ImageHttp,
    resp: &Value,
    secrets: &[String],
) -> Result<(Vec<u8>, Option<String>), String> {
    if let Some(err) = resp.get("error") {
        let raw = serde_json::to_vec(&json!({"error": err})).unwrap_or_default();
        let msg = crate::providers::http::safe_error_text(&raw, 200, secrets);
        return Err(format!("openrouter error: {msg}"));
    }
    let Some(message) = resp
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("message"))
    else {
        return Err("openrouter returned no choices".into());
    };

    // 1. OpenRouter's primary image modality location: `choices[0].message.images`.
    if let Some(images) = message.get("images").and_then(Value::as_array) {
        for item in images {
            if let Some(found) = extract_image_from_value(client, "openrouter", item, secrets)? {
                return Ok(found);
            }
        }
    }

    // 2. Fallback: multimodal `choices[0].message.content` array or data URL in string.
    if let Some(content) = message.get("content") {
        match content {
            Value::Array(parts) => {
                for part in parts {
                    if let Some(found) =
                        extract_image_from_value(client, "openrouter", part, secrets)?
                    {
                        return Ok(found);
                    }
                }
            }
            Value::String(text) => {
                if let Some(data_url) = find_embedded_image_data_url(text) {
                    return decode_base64_payload(data_url);
                }
            }
            _ => {}
        }
    }

    Err("openrouter response contained no image data".into())
}

fn extract_image_from_value(
    client: &ImageHttp,
    vendor: &str,
    val: &Value,
    secrets: &[String],
) -> Result<Option<(Vec<u8>, Option<String>)>, String> {
    match val {
        Value::String(s) => {
            if let Some(data_url) = find_embedded_image_data_url(s) {
                return decode_base64_payload(data_url).map(Some);
            }
            if s.starts_with("https://") || s.starts_with("http://") {
                return fetch_image_url(client, vendor, s, secrets).map(Some);
            }
            Ok(None)
        }
        Value::Object(map) => {
            if let Some(b64) = map.get("b64_json").and_then(Value::as_str)
                && !b64.trim().is_empty()
            {
                return decode_base64_payload(b64).map(Some);
            }
            if let Some(image_url) = map.get("image_url") {
                let target = match image_url {
                    Value::String(s) => Some(s.as_str()),
                    Value::Object(m) => m.get("url").and_then(Value::as_str),
                    _ => None,
                };
                if let Some(url) = target
                    && !url.trim().is_empty()
                {
                    return fetch_image_url(client, vendor, url, secrets).map(Some);
                }
            }
            if let Some(url) = map.get("url").and_then(Value::as_str)
                && !url.trim().is_empty()
            {
                return fetch_image_url(client, vendor, url, secrets).map(Some);
            }
            if let Some(inline) = map.get("inlineData").or_else(|| map.get("inline_data"))
                && let Some(data) = inline.get("data").and_then(Value::as_str)
                && !data.trim().is_empty()
            {
                let mime = inline
                    .get("mimeType")
                    .or_else(|| inline.get("mime_type"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let (bytes, data_mime) = decode_base64_payload(data)?;
                return Ok(Some((bytes, mime.or(data_mime))));
            }
            if let Some(source) = map.get("source")
                && let Some(data) = source.get("data").and_then(Value::as_str)
                && !data.trim().is_empty()
            {
                let mime = source
                    .get("media_type")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let (bytes, data_mime) = decode_base64_payload(data)?;
                return Ok(Some((bytes, mime.or(data_mime))));
            }
            if let Some(text) = map.get("text").and_then(Value::as_str)
                && let Some(data_url) = find_embedded_image_data_url(text)
            {
                return decode_base64_payload(data_url).map(Some);
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn find_embedded_image_data_url(text: &str) -> Option<&str> {
    let lower = text.to_ascii_lowercase();
    let start = lower.find("data:image/")?;
    let rest = &text[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '"' | '\'' | '<' | '>'))
        .unwrap_or(rest.len());
    Some(&rest[..end])
}

// ── Ollama ──────────────────────────────────────────────────────────────────

/// Preferred Ollama image model prefixes/names, highest priority first.
const OLLAMA_PREFERRED_IMAGE_MODELS: &[&str] = &["x/z-image-turbo", "x/flux2-klein"];

fn ollama_urls(
    override_url: Option<&str>,
    env: &Env,
    cleartext_ok: bool,
) -> Result<(String, String), String> {
    let base = resolve_base_url(
        "ollama",
        override_url,
        env,
        Some("FREEFALL_OLLAMA_BASE_URL"),
        Some(OLLAMA_DEFAULT_BASE_URL),
        cleartext_ok,
    )?;
    let api_root = base.strip_suffix("/v1").unwrap_or(&base).to_string();
    let v1_base = if base.ends_with("/v1") {
        base
    } else {
        format!("{base}/v1")
    };
    Ok((api_root, v1_base))
}

fn is_ollama_image_model(name: &str, show: Option<&Value>) -> bool {
    if let Some(info) = show {
        if let Some(caps) = info.get("capabilities").and_then(Value::as_array) {
            let has_img_cap = caps.iter().any(|c| {
                c.as_str().is_some_and(|s| {
                    let s = s.to_ascii_lowercase();
                    s == "image"
                        || s == "image-generation"
                        || s == "image_generation"
                        || s == "diffusion"
                })
            });
            if has_img_cap {
                return true;
            }
        }
        if let Some(arch) = info
            .get("model_info")
            .and_then(|m| m.get("general.architecture"))
            .and_then(Value::as_str)
        {
            let a = arch.to_ascii_lowercase();
            if ["flux", "diffusion", "z-image", "zimage", "sdxl", "imagen"]
                .iter()
                .any(|k| a.contains(k))
            {
                return true;
            }
        }
        if let Some(family) = info
            .get("details")
            .and_then(|d| d.get("family"))
            .and_then(Value::as_str)
        {
            let f = family.to_ascii_lowercase();
            if ["flux", "diffusion", "z-image", "zimage", "sdxl", "imagen"]
                .iter()
                .any(|k| f.contains(k))
            {
                return true;
            }
        }
    }
    let lower = name.to_ascii_lowercase();
    let not_image = ["embed", "whisper", "tts", "asr", "rerank"];
    if not_image.iter().any(|k| lower.contains(k)) {
        return false;
    }
    [
        "z-image",
        "flux",
        "sdxl",
        "stable-diffusion",
        "diffusion",
        "image-gen",
        "qwen-image",
        "imagen",
        "pixart",
        "hidream",
        "chroma",
    ]
    .iter()
    .any(|k| lower.contains(k))
}

fn rank_ollama_image_models(models: Vec<String>) -> Vec<String> {
    let mut deduped = Vec::new();
    for m in models {
        if !deduped.contains(&m) {
            deduped.push(m);
        }
    }
    deduped.sort_by(|a, b| {
        let rank = |name: &str| {
            let lower = name.to_ascii_lowercase();
            let base = lower.split(':').next().unwrap_or(&lower);
            OLLAMA_PREFERRED_IMAGE_MODELS
                .iter()
                .position(|p| base == *p || lower.starts_with(p))
                .unwrap_or(OLLAMA_PREFERRED_IMAGE_MODELS.len())
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()))
    });
    deduped.truncate(MAX_LISTED_MODELS);
    deduped
}

fn list_ollama_models(
    client: &ImageHttp,
    base_url: Option<&str>,
    env: &Env,
    secrets: &[String],
    cleartext_ok: bool,
) -> ModelList {
    let (api_root, _) = match ollama_urls(base_url, env, cleartext_ok) {
        Ok(u) => u,
        Err(e) => {
            return ModelList {
                models: vec![],
                default: String::new(),
                problem: Some(scrub_error(&e, secrets)),
            };
        }
    };
    let tags_url = format!("{api_root}/api/tags");
    let tags = match client.get_json(&tags_url, &[]) {
        Ok(t) => t,
        Err(Failure::Transport(_)) => {
            return ModelList {
                models: vec![],
                default: String::new(),
                problem: Some("Ollama is not running".into()),
            };
        }
        Err(f) => {
            return ModelList {
                models: vec![],
                default: String::new(),
                problem: Some(format_failure(f, &tags_url, secrets)),
            };
        }
    };

    let names: Vec<String> = tags
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_string))
        .collect();

    let show_url = format!("{api_root}/api/show");
    let show_headers = [("content-type", "application/json".to_string())];
    let mut image_models = Vec::new();
    for name in names {
        let show = client
            .post_json(&show_url, &show_headers, &json!({"model": name}))
            .ok();
        if is_ollama_image_model(&name, show.as_ref()) {
            image_models.push(name);
        }
    }

    let models = rank_ollama_image_models(image_models);
    let default = models.first().cloned().unwrap_or_default();
    let problem = models.is_empty().then(|| {
        "no image generation models pulled in Ollama (try: ollama pull x/z-image-turbo)".to_string()
    });
    ModelList {
        models,
        default,
        problem,
    }
}

#[allow(clippy::too_many_arguments)]
fn generate_ollama(
    gen_client: &ImageHttp,
    list_client: &ImageHttp,
    requested_model: Option<&str>,
    base_url: Option<&str>,
    prompt: &str,
    env: &Env,
    secrets: &[String],
    cleartext_ok: bool,
) -> Result<GeneratedImage, String> {
    let (_, v1_base) = ollama_urls(base_url, env, cleartext_ok)?;
    let model = if is_auto_model(requested_model) {
        let list = list_ollama_models(list_client, base_url, env, secrets, cleartext_ok);
        if list.default.is_empty() {
            return Err(list.problem.unwrap_or_else(|| {
                "no Ollama image model available (try: ollama pull x/z-image-turbo)".into()
            }));
        }
        list.default
    } else {
        requested_model.unwrap_or("").trim().to_string()
    };

    let url = format!("{v1_base}/images/generations");
    let headers = [("content-type", "application/json".to_string())];
    let body = json!({
        "model": model,
        "prompt": prompt,
        "response_format": "b64_json",
        "size": "512x512",
        "n": 1
    });
    let resp = gen_client
        .post_json(&url, &headers, &body)
        .map_err(|f| format_failure(f, &url, secrets))?;
    let (bytes, mime) = extract_openai_style_image(gen_client, "ollama", &resp, secrets)?;
    let has_alpha_hint = detect_alpha_hint(&bytes, mime.as_deref(), false);
    Ok(GeneratedImage {
        model,
        bytes,
        has_alpha_hint,
    })
}

// ── oMLX ────────────────────────────────────────────────────────────────────

const OMLX_EXCLUDED_TOKENS: &[&str] = &[
    "tts", "asr", "whisper", "parakeet", "embed", "speech", "voice",
];

fn resolve_omlx_config(
    override_url: Option<&str>,
    env: &Env,
    secrets: &mut Vec<String>,
    cleartext_ok: bool,
) -> Result<(String, Option<String>), String> {
    let explicit_url = override_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| env_get(env, "FREEFALL_OPENAI_COMPATIBLE_BASE_URL"));

    let mut key = env_get(env, "OPENAI_COMPATIBLE_API_KEY").map(str::to_string);

    let base = if let Some(u) = explicit_url {
        u.trim_end_matches('/').to_string()
    } else {
        let (from_home_url, from_home_key) = read_omlx_home(env);
        if key.is_none() {
            key = from_home_key;
        }
        from_home_url.unwrap_or_else(|| OMLX_DEFAULT_BASE_URL.to_string())
    };

    if let Some(ref k) = key {
        add_secret(secrets, k);
    }
    check_base_url("omlx", &base, cleartext_ok)?;
    Ok((base, key))
}

fn format_omlx_base_url(raw_host: &str, port: u16) -> String {
    let trimmed = raw_host.trim().trim_matches(['[', ']']);
    let host = if trimmed.is_empty() || trimmed == "0.0.0.0" || trimmed == "::" {
        "127.0.0.1"
    } else {
        trimmed
    };
    if host.contains(':') {
        format!("http://[{host}]:{port}/v1")
    } else {
        format!("http://{host}:{port}/v1")
    }
}

fn read_omlx_home(env: &Env) -> (Option<String>, Option<String>) {
    let Some(home) = env_get(env, "HOME") else {
        return (None, None);
    };
    let omlx_dir = Path::new(home).join(".omlx");
    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 8000;
    let mut found_settings = false;
    if let Ok(raw) = std::fs::read_to_string(omlx_dir.join("settings.json"))
        && let Ok(json) = serde_json::from_str::<Value>(&raw)
        && let Some(server) = json.get("server")
    {
        found_settings = true;
        if let Some(h) = server.get("host").and_then(Value::as_str) {
            host = h.trim().to_string();
        }
        if let Some(p) = server.get("port").and_then(Value::as_u64)
            && (1..=65535).contains(&p)
        {
            port = p as u16;
        }
    }
    let key = std::fs::read_to_string(omlx_dir.join("api-key"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let url = found_settings.then(|| format_omlx_base_url(&host, port));
    (url, key)
}

fn parse_omlx_models(json: &Value) -> Vec<String> {
    let mut models: Vec<String> = json
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .map(str::trim)
        .filter(|id| {
            !id.is_empty()
                && !OMLX_EXCLUDED_TOKENS
                    .iter()
                    .any(|tok| id.to_ascii_lowercase().contains(tok))
        })
        .map(str::to_string)
        .collect();
    let mut deduped = Vec::new();
    for m in models.drain(..) {
        if !deduped.contains(&m) {
            deduped.push(m);
        }
    }
    // Prefer image-like models first while preserving all non-speech/embedding models.
    deduped.sort_by_key(|id| {
        let lower = id.to_ascii_lowercase();
        let looks_image = ["flux", "z-image", "sdxl", "diffusion", "image"]
            .iter()
            .any(|k| lower.contains(k));
        !looks_image
    });
    deduped.truncate(MAX_LISTED_MODELS);
    deduped
}

fn list_omlx_models(
    client: &ImageHttp,
    base_url: Option<&str>,
    env: &Env,
    secrets: &mut Vec<String>,
    cleartext_ok: bool,
) -> ModelList {
    let (base, key) = match resolve_omlx_config(base_url, env, secrets, cleartext_ok) {
        Ok(cfg) => cfg,
        Err(e) => {
            return ModelList {
                models: vec![],
                default: String::new(),
                problem: Some(scrub_error(&e, secrets)),
            };
        }
    };
    let mut headers = Vec::new();
    if let Some(k) = key {
        headers.push(("authorization", format!("Bearer {k}")));
    }
    let url = format!("{base}/models");
    match client.get_json(&url, &headers) {
        Ok(body) => {
            let models = parse_omlx_models(&body);
            let default = models.first().cloned().unwrap_or_default();
            let problem = models
                .is_empty()
                .then(|| "no models available on oMLX".to_string());
            ModelList {
                models,
                default,
                problem,
            }
        }
        Err(Failure::Transport(_)) => ModelList {
            models: vec![],
            default: String::new(),
            problem: Some("oMLX is not running".into()),
        },
        Err(f) => ModelList {
            models: vec![],
            default: String::new(),
            problem: Some(format_failure(f, &url, secrets)),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn generate_omlx(
    gen_client: &ImageHttp,
    list_client: &ImageHttp,
    requested_model: Option<&str>,
    base_url: Option<&str>,
    prompt: &str,
    env: &Env,
    secrets: &mut Vec<String>,
    cleartext_ok: bool,
) -> Result<GeneratedImage, String> {
    let (base, key) = resolve_omlx_config(base_url, env, secrets, cleartext_ok)?;
    let model = if is_auto_model(requested_model) {
        let list = list_omlx_models(list_client, base_url, env, secrets, cleartext_ok);
        if list.default.is_empty() {
            return Err(list
                .problem
                .unwrap_or_else(|| "no oMLX model available (pass --model <id>)".into()));
        }
        list.default
    } else {
        requested_model.unwrap_or("").trim().to_string()
    };

    let url = format!("{base}/images/generations");
    let mut headers = vec![("content-type", "application/json".to_string())];
    if let Some(k) = key {
        headers.push(("authorization", format!("Bearer {k}")));
    }
    let body = json!({
        "model": model,
        "prompt": prompt,
        "response_format": "b64_json",
        "n": 1
    });
    let resp = match gen_client.post_json(&url, &headers, &body) {
        Ok(r) => r,
        Err(Failure::Status(code @ (404 | 405 | 501), _)) => {
            return Err(format!(
                "this oMLX server/model does not expose /v1/images/generations yet (HTTP {code})"
            ));
        }
        Err(f) => return Err(format_failure(f, &url, secrets)),
    };
    let (bytes, mime) = extract_openai_style_image(gen_client, "omlx", &resp, secrets)?;
    let has_alpha_hint = detect_alpha_hint(&bytes, mime.as_deref(), false);
    Ok(GeneratedImage {
        model,
        bytes,
        has_alpha_hint,
    })
}

// ── Custom OpenAI-compatible ────────────────────────────────────────────────

fn list_custom_models(
    client: &ImageHttp,
    base_url: Option<&str>,
    env: &Env,
    secrets: &[String],
    cleartext_ok: bool,
) -> ModelList {
    let base = match base_url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) => {
            let trimmed = u.trim_end_matches('/').to_string();
            if let Err(e) = check_base_url("custom", &trimmed, cleartext_ok) {
                return ModelList {
                    models: vec![],
                    default: String::new(),
                    problem: Some(scrub_error(&e, secrets)),
                };
            }
            trimmed
        }
        None => {
            return ModelList {
                models: vec![],
                default: String::new(),
                problem: Some("custom image provider requires --base-url".into()),
            };
        }
    };
    let mut headers = Vec::new();
    if let Some(key) = env_get(env, "CUSTOM_IMAGE_API_KEY") {
        headers.push(("authorization", format!("Bearer {key}")));
    }
    let url = format!("{base}/models");
    match client.get_json(&url, &headers) {
        Ok(body) => {
            let mut models: Vec<String> = body
                .get("data")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|m| m.get("id").and_then(Value::as_str))
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .collect();
            models.truncate(MAX_LISTED_MODELS);
            let default = models.first().cloned().unwrap_or_default();
            let problem = models
                .is_empty()
                .then(|| "no models returned by custom server".to_string());
            ModelList {
                models,
                default,
                problem,
            }
        }
        Err(f) => ModelList {
            models: vec![],
            default: String::new(),
            problem: Some(format_failure(f, &url, secrets)),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn generate_custom(
    client: &ImageHttp,
    requested_model: Option<&str>,
    base_url: Option<&str>,
    prompt: &str,
    env: &Env,
    secrets: &[String],
    cleartext_ok: bool,
) -> Result<GeneratedImage, String> {
    let raw_base = base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "custom image provider requires --base-url".to_string())?;
    let base = raw_base.trim_end_matches('/').to_string();
    check_base_url("custom", &base, cleartext_ok)?;

    let model = requested_model
        .map(str::trim)
        .filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("auto"))
        .unwrap_or("")
        .to_string();

    let url = format!("{base}/images/generations");
    let mut headers = vec![("content-type", "application/json".to_string())];
    if let Some(key) = env_get(env, "CUSTOM_IMAGE_API_KEY") {
        headers.push(("authorization", format!("Bearer {key}")));
    }
    let mut payload = Map::new();
    if !model.is_empty() {
        payload.insert("model".into(), json!(model));
    }
    payload.insert("prompt".into(), json!(prompt));
    payload.insert("response_format".into(), json!("b64_json"));
    payload.insert("n".into(), json!(1));
    let body = Value::Object(payload);

    let resp = client
        .post_json(&url, &headers, &body)
        .map_err(|f| format_failure(f, &url, secrets))?;
    let (bytes, mime) = extract_openai_style_image(client, "custom", &resp, secrets)?;
    let has_alpha_hint = detect_alpha_hint(&bytes, mime.as_deref(), false);
    Ok(GeneratedImage {
        model,
        bytes,
        has_alpha_hint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, VecDeque};
    use std::io::{BufRead, BufReader, Cursor, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[derive(Debug)]
    struct SeenRequest {
        method: String,
        path: String,
        headers: BTreeMap<String, String>,
        body: Value,
    }

    struct MockReply {
        status: u16,
        content_type: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl MockReply {
        fn json(status: u16, body: Value) -> Self {
            Self {
                status,
                content_type: "application/json".into(),
                headers: vec![],
                body: serde_json::to_vec(&body).unwrap(),
            }
        }

        fn binary(status: u16, content_type: &str, body: Vec<u8>) -> Self {
            Self {
                status,
                content_type: content_type.into(),
                headers: vec![],
                body,
            }
        }

        fn redirect(status: u16, location: &str) -> Self {
            Self {
                status,
                content_type: "text/plain".into(),
                headers: vec![("location".into(), location.into())],
                body: Vec::new(),
            }
        }
    }

    #[derive(Default)]
    struct MockServer {
        replies: VecDeque<MockReply>,
        seen: Vec<SeenRequest>,
    }

    fn start_mock_server() -> (u16, Arc<Mutex<MockServer>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(MockServer::default()));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut conn) = conn else { continue };
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() || first.is_empty() {
                    continue;
                }
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                let mut headers = BTreeMap::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() {
                        break;
                    }
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                    }
                }
                let len: usize = headers
                    .get("content-length")
                    .and_then(|l| l.parse().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; len];
                if len > 0 {
                    reader.read_exact(&mut body).unwrap();
                }
                let reply = {
                    let mut s = shared.lock().unwrap();
                    s.seen.push(SeenRequest {
                        method,
                        path,
                        headers,
                        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                    });
                    s.replies
                        .pop_front()
                        .expect("mock server should have a reply queued")
                };
                let mut extra_headers = String::new();
                for (k, v) in &reply.headers {
                    extra_headers.push_str(&format!("{k}: {v}\r\n"));
                }
                let head = format!(
                    "HTTP/1.1 {} Mock\r\ncontent-type: {}\r\ncontent-length: {}\r\n{}connection: close\r\n\r\n",
                    reply.status,
                    reply.content_type,
                    reply.body.len(),
                    extra_headers
                );
                let _ = conn.write_all(head.as_bytes());
                let _ = conn.write_all(&reply.body);
            }
        });
        (port, state)
    }

    fn env_with(pairs: &[(&str, &str)]) -> Env {
        Env(pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect())
    }

    fn sample_rgba_png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([124, 92, 255, 180]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn sample_rgb_png() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb([255, 140, 0]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn sample_jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb([40, 120, 220]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    #[test]
    fn gemini_ranks_nano_banana_highest_then_gemini_image_by_version() {
        let ranked = rank_gemini_image_models([
            "models/gemini-2.5-flash",
            "models/gemini-2.0-flash-exp-image-generation",
            "models/gemini-2.5-flash-image-preview",
            "models/gemini-2.5-flash-image",
            "models/gemini-3.1-flash-image",
            "models/gemini-nano-banana-2.1",
            "models/gemini-nano-banana-3-preview",
            "models/gemini-nano-banana-3",
            "models/gemini-nano-banana-2",
            "models/gemini-embedding-001",
        ]);
        assert_eq!(
            ranked,
            vec![
                "gemini-nano-banana-3",
                "gemini-nano-banana-3-preview",
                "gemini-nano-banana-2.1",
                "gemini-nano-banana-2",
                "gemini-3.1-flash-image",
                "gemini-2.5-flash-image",
                "gemini-2.5-flash-image-preview",
                "gemini-2.0-flash-exp-image-generation",
            ]
        );
    }

    #[test]
    fn gemini_auto_latest_discovers_and_generates_inline_rgba_png() {
        let (port, server) = start_mock_server();
        let png = sample_rgba_png();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        {
            let mut s = server.lock().unwrap();
            s.replies.push_back(MockReply::json(
                200,
                json!({
                    "models": [
                        {"name": "models/gemini-2.5-flash", "supportedGenerationMethods": ["generateContent"]},
                        {"name": "models/gemini-nano-banana-2.1", "supportedGenerationMethods": ["generateContent"]},
                        {"name": "models/gemini-nano-banana-3", "supportedGenerationMethods": ["generateContent"]},
                        {"name": "models/gemini-3.1-flash-image", "supportedGenerationMethods": ["generateContent"]}
                    ]
                }),
            ));
            s.replies.push_back(MockReply::json(
                200,
                json!({
                    "candidates": [{
                        "content": {
                            "parts": [{
                                "inlineData": {
                                    "mimeType": "image/png",
                                    "data": b64
                                }
                            }]
                        }
                    }]
                }),
            ));
        }

        let env = env_with(&[("GEMINI_API_KEY", "test-gemini-dummy-key-0000")]);
        let req = GenerateRequest {
            provider: "gemini".into(),
            model: Some("auto".into()),
            base_url: Some(format!("http://127.0.0.1:{port}/v1beta")),
            prompt: "cute purple owl mascot".into(),
        };
        let generated = generate_image(&req, &env).unwrap();
        assert_eq!(generated.model, "gemini-nano-banana-3");
        assert!(generated.has_alpha_hint);
        assert_eq!(generated.bytes, png);

        let seen = &server.lock().unwrap().seen;
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].method, "GET");
        assert_eq!(seen[0].path, "/v1beta/models");
        assert_eq!(
            seen[0].headers.get("x-goog-api-key").map(String::as_str),
            Some("test-gemini-dummy-key-0000")
        );
        assert_eq!(seen[1].method, "POST");
        assert_eq!(
            seen[1].path,
            "/v1beta/models/gemini-nano-banana-3:generateContent"
        );
        assert_eq!(
            seen[1].body["generationConfig"]["responseModalities"],
            json!(["IMAGE"])
        );
    }

    #[test]
    fn gemini_falls_back_to_nano_banana_3_when_models_list_has_none() {
        let (port, server) = start_mock_server();
        let png = sample_rgba_png();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        {
            let mut s = server.lock().unwrap();
            s.replies
                .push_back(MockReply::json(200, json!({"models": []})));
            s.replies.push_back(MockReply::json(
                200,
                json!({
                    "candidates": [{
                        "content": {
                            "parts": [{"inlineData": {"mimeType": "image/png", "data": b64}}]
                        }
                    }]
                }),
            ));
        }
        let env = env_with(&[("GEMINI_API_KEY", "test-gemini-fallback-0000")]);
        let generated = generate_image(
            &GenerateRequest {
                provider: "gemini".into(),
                model: None,
                base_url: Some(format!("http://127.0.0.1:{port}/v1beta")),
                prompt: "floating fox".into(),
            },
            &env,
        )
        .unwrap();
        assert_eq!(generated.model, GEMINI_FALLBACK_MODEL);
        assert_eq!(generated.bytes, png);
    }

    #[test]
    fn openai_requests_transparent_png_and_decodes_b64() {
        let (port, server) = start_mock_server();
        let png = sample_rgba_png();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        server
            .lock()
            .unwrap()
            .replies
            .push_back(MockReply::json(200, json!({"data": [{"b64_json": b64}]})));

        let env = env_with(&[("OPENAI_API_KEY", "test-openai-dummy-key-0000")]);
        let generated = generate_image(
            &GenerateRequest {
                provider: "openai".into(),
                model: None,
                base_url: Some(format!("http://127.0.0.1:{port}/v1")),
                prompt: "sleepy cosmic owl".into(),
            },
            &env,
        )
        .unwrap();
        assert_eq!(generated.model, "gpt-image-1");
        assert!(generated.has_alpha_hint);
        assert_eq!(generated.bytes, png);

        let seen = &server.lock().unwrap().seen;
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].path, "/v1/images/generations");
        assert_eq!(
            seen[0].headers.get("authorization").map(String::as_str),
            Some("Bearer test-openai-dummy-key-0000")
        );
        assert_eq!(seen[0].body["model"], json!("gpt-image-1"));
        assert_eq!(seen[0].body["background"], json!("transparent"));
        assert_eq!(seen[0].body["output_format"], json!("png"));
        assert_eq!(seen[0].body["size"], json!("1024x1024"));
    }

    #[test]
    fn openrouter_lists_image_output_models_and_extracts_message_image() {
        let (port, server) = start_mock_server();
        let png = sample_rgb_png();
        let data_url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&png)
        );
        {
            let mut s = server.lock().unwrap();
            s.replies.push_back(MockReply::json(
                200,
                json!({
                    "data": [
                        {"id": "openai/gpt-5", "architecture": {"output_modalities": ["text"]}},
                        {"id": "black-forest-labs/flux.2-pro", "architecture": {"output_modalities": ["image"]}},
                        {"id": "google/gemini-3.1-flash-image", "architecture": {"output_modalities": ["text", "image"]}}
                    ]
                }),
            ));
            s.replies.push_back(MockReply::json(
                200,
                json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "Here is your companion",
                            "images": [{
                                "type": "image_url",
                                "image_url": {"url": data_url}
                            }]
                        }
                    }]
                }),
            ));
        }

        let base = format!("http://127.0.0.1:{port}/api/v1");
        let env = env_with(&[("OPENROUTER_API_KEY", "test-openrouter-dummy-0000")]);
        let list = list_models(
            &ListModelsRequest {
                provider: "openrouter".into(),
                base_url: Some(base.clone()),
            },
            &env,
        )
        .unwrap();
        assert_eq!(
            list.models,
            vec![
                "google/gemini-3.1-flash-image",
                "black-forest-labs/flux.2-pro",
            ]
        );
        assert_eq!(list.default, "google/gemini-3.1-flash-image");
        assert_eq!(list.problem, None);

        let generated = generate_image(
            &GenerateRequest {
                provider: "openrouter".into(),
                model: None,
                base_url: Some(base),
                prompt: "golden robot buddy".into(),
            },
            &env,
        )
        .unwrap();
        assert_eq!(generated.model, "google/gemini-3.1-flash-image");
        assert!(!generated.has_alpha_hint);
        assert_eq!(generated.bytes, png);

        let seen = &server.lock().unwrap().seen;
        assert_eq!(seen[1].path, "/api/v1/chat/completions");
        assert_eq!(seen[1].body["modalities"], json!(["image", "text"]));
    }

    #[test]
    fn ollama_lists_preferred_image_models_and_generates_b64_json() {
        let (port, server) = start_mock_server();
        let jpeg = sample_jpeg();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg);
        {
            let mut s = server.lock().unwrap();
            s.replies.push_back(MockReply::json(
                200,
                json!({
                    "models": [
                        {"name": "gemma4:26b"},
                        {"name": "x/flux2-klein:latest"},
                        {"name": "x/z-image-turbo:latest"}
                    ]
                }),
            ));
            s.replies.push_back(MockReply::json(
                200,
                json!({"capabilities": ["completion", "vision"]}),
            ));
            s.replies
                .push_back(MockReply::json(200, json!({"capabilities": ["image"]})));
            s.replies
                .push_back(MockReply::json(200, json!({"capabilities": ["image"]})));
            s.replies
                .push_back(MockReply::json(200, json!({"data": [{"b64_json": b64}]})));
        }

        let base = format!("http://127.0.0.1:{port}/v1");
        let env = env_with(&[("FREEFALL_OLLAMA_BASE_URL", &base)]);
        let list = list_models(
            &ListModelsRequest {
                provider: "ollama".into(),
                base_url: None,
            },
            &env,
        )
        .unwrap();
        assert_eq!(
            list.models,
            vec!["x/z-image-turbo:latest", "x/flux2-klein:latest"]
        );
        assert_eq!(list.default, "x/z-image-turbo:latest");
        assert_eq!(list.problem, None);

        let generated = generate_image(
            &GenerateRequest {
                provider: "ollama".into(),
                model: Some("x/z-image-turbo:latest".into()),
                base_url: None,
                prompt: "neon dragon plush".into(),
            },
            &env,
        )
        .unwrap();
        assert_eq!(generated.model, "x/z-image-turbo:latest");
        assert!(!generated.has_alpha_hint);
        assert_eq!(generated.bytes, jpeg);

        let seen = &server.lock().unwrap().seen;
        let gen_req = seen.last().unwrap();
        assert_eq!(gen_req.path, "/v1/images/generations");
        assert_eq!(gen_req.body["response_format"], json!("b64_json"));
        assert_eq!(gen_req.body["size"], json!("512x512"));
    }

    #[test]
    fn omlx_lists_filtered_models_generates_and_handles_404_gracefully() {
        let (port, server) = start_mock_server();
        let png = sample_rgb_png();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        {
            let mut s = server.lock().unwrap();
            s.replies.push_back(MockReply::json(
                200,
                json!({
                    "data": [
                        {"id": "mlx-community/whisper-large-v3"},
                        {"id": "mlx-community/bge-embed-large"},
                        {"id": "mlx-community/qwen3-vl-8b"},
                        {"id": "mlx-community/flux-schnell-4bit"}
                    ]
                }),
            ));
            s.replies
                .push_back(MockReply::json(200, json!({"data": [{"b64_json": b64}]})));
            s.replies
                .push_back(MockReply::json(404, json!({"detail": "Not Found"})));
        }

        let base = format!("http://127.0.0.1:{port}/v1");
        let env = env_with(&[
            ("FREEFALL_OPENAI_COMPATIBLE_BASE_URL", &base),
            ("OPENAI_COMPATIBLE_API_KEY", "test-omlx-dummy-key-0000"),
        ]);

        let list = list_models(
            &ListModelsRequest {
                provider: "omlx".into(),
                base_url: None,
            },
            &env,
        )
        .unwrap();
        assert_eq!(
            list.models,
            vec![
                "mlx-community/flux-schnell-4bit",
                "mlx-community/qwen3-vl-8b"
            ]
        );
        assert_eq!(list.default, "mlx-community/flux-schnell-4bit");
        assert_eq!(list.problem, None);

        let ok = generate_image(
            &GenerateRequest {
                provider: "omlx".into(),
                model: Some("mlx-community/flux-schnell-4bit".into()),
                base_url: None,
                prompt: "crystal star buddy".into(),
            },
            &env,
        )
        .unwrap();
        assert_eq!(ok.bytes, png);

        let err = generate_image(
            &GenerateRequest {
                provider: "omlx".into(),
                model: Some("mlx-community/qwen3-vl-8b".into()),
                base_url: None,
                prompt: "crystal star buddy".into(),
            },
            &env,
        )
        .unwrap_err();
        assert!(
            err.contains("/v1/images/generations"),
            "expected friendly unsupported-endpoint error, got: {err}"
        );
        assert!(err.contains("404"), "got: {err}");
    }

    #[test]
    fn custom_supports_url_fetch_and_refuses_cleartext_non_loopback() {
        // 1. Cleartext non-loopback base URL must be refused before any network call.
        let env = env_with(&[("CUSTOM_IMAGE_API_KEY", "test-custom-dummy-key-0000")]);
        let err = generate_image(
            &GenerateRequest {
                provider: "custom".into(),
                model: Some("flux".into()),
                base_url: Some("http://images.example.com/v1".into()),
                prompt: "fox".into(),
            },
            &env,
        )
        .unwrap_err();
        assert!(err.contains("cleartext http://"), "got: {err}");

        // 2. Returned cleartext non-loopback download URL must also be refused.
        let (port, server) = start_mock_server();
        server.lock().unwrap().replies.push_back(MockReply::json(
            200,
            json!({"data": [{"url": "http://cdn.example.com/out.png"}]}),
        ));
        let err = generate_image(
            &GenerateRequest {
                provider: "custom".into(),
                model: Some("flux".into()),
                base_url: Some(format!("http://127.0.0.1:{port}/v1")),
                prompt: "fox".into(),
            },
            &env,
        )
        .unwrap_err();
        assert!(err.contains("cleartext http://"), "got: {err}");

        // 3. Loopback returned URL succeeds and does NOT forward API key header.
        let png = sample_rgba_png();
        {
            let mut s = server.lock().unwrap();
            s.replies.push_back(MockReply::json(
                200,
                json!({"data": [{"url": format!("http://127.0.0.1:{port}/files/fox.png")}]}),
            ));
            s.replies
                .push_back(MockReply::binary(200, "image/png", png.clone()));
        }
        let ok = generate_image(
            &GenerateRequest {
                provider: "custom".into(),
                model: Some("flux".into()),
                base_url: Some(format!("http://127.0.0.1:{port}/v1")),
                prompt: "fox".into(),
            },
            &env,
        )
        .unwrap();
        assert_eq!(ok.bytes, png);
        assert!(ok.has_alpha_hint);

        let seen = &server.lock().unwrap().seen;
        let post_req = &seen[seen.len() - 2];
        let get_req = &seen[seen.len() - 1];
        assert_eq!(
            post_req.headers.get("authorization").map(String::as_str),
            Some("Bearer test-custom-dummy-key-0000")
        );
        assert_eq!(get_req.path, "/files/fox.png");
        assert!(
            !get_req.headers.contains_key("authorization"),
            "API key must never be forwarded to image download URLs"
        );
    }

    #[test]
    fn errors_redact_api_keys_from_server_responses() {
        let (port, server) = start_mock_server();
        let secret = "test-openai-redact-value-0000";
        server.lock().unwrap().replies.push_back(MockReply::json(
            401,
            json!({
                "error": {
                    "message": format!("Invalid API key provided: Bearer {secret} (raw={secret})")
                }
            }),
        ));

        let env = env_with(&[("OPENAI_API_KEY", secret)]);
        let err = generate_image(
            &GenerateRequest {
                provider: "openai".into(),
                model: Some("gpt-image-1".into()),
                base_url: Some(format!("http://127.0.0.1:{port}/v1")),
                prompt: "tiny ghost".into(),
            },
            &env,
        )
        .unwrap_err();
        assert!(!err.contains(secret), "secret leaked in error: {err}");
        assert!(
            err.contains("[redacted]"),
            "expected redaction marker: {err}"
        );
    }

    #[test]
    fn cli_generate_writes_file_and_prints_json_contract() {
        let (port, server) = start_mock_server();
        let png = sample_rgba_png();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        server
            .lock()
            .unwrap()
            .replies
            .push_back(MockReply::json(200, json!({"data": [{"b64_json": b64}]})));

        let out_path =
            std::env::temp_dir().join(format!("pilot-brain-image-test-{}.png", std::process::id()));
        let _ = std::fs::remove_file(&out_path);

        let args: Vec<String> = [
            "generate",
            "--provider",
            "openai",
            "--base-url",
            &format!("http://127.0.0.1:{port}/v1"),
            "--prompt",
            "star mascot",
            "--out",
            out_path.to_str().unwrap(),
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect();

        let env = env_with(&[("OPENAI_API_KEY", "test-cli-dummy-key-0000")]);
        let res = run_cli(&args, &env);
        assert_eq!(res.code, 0, "stderr: {}", res.stderr);
        let parsed: GenerateOutput = serde_json::from_str(res.stdout.trim()).unwrap();
        assert_eq!(parsed.model, "gpt-image-1");
        assert!(parsed.has_alpha_hint);
        assert_eq!(std::fs::read(&out_path).unwrap(), png);
        let _ = std::fs::remove_file(&out_path);
    }

    #[test]
    fn read_capped_rejects_payloads_above_limit() {
        let data = vec![0xABu8; 32];
        assert_eq!(read_capped(Cursor::new(&data), 32).unwrap().len(), 32);
        let err = read_capped(Cursor::new(&data), 16).unwrap_err();
        assert!(err.contains("exceeded maximum allowed size"), "got: {err}");
    }

    #[test]
    fn openrouter_extracts_embedded_content_data_url_fallback() {
        let (port, server) = start_mock_server();
        let png = sample_rgba_png();
        let data_url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&png)
        );
        server.lock().unwrap().replies.push_back(MockReply::json(
            200,
            json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": format!("![companion]({data_url})")
                    }
                }]
            }),
        ));

        let env = env_with(&[("OPENROUTER_API_KEY", "test-openrouter-content-00")]);
        let generated = generate_image(
            &GenerateRequest {
                provider: "openrouter".into(),
                model: Some("google/gemini-3.1-flash-image".into()),
                base_url: Some(format!("http://127.0.0.1:{port}/api/v1")),
                prompt: "floating cat".into(),
            },
            &env,
        )
        .unwrap();
        assert_eq!(generated.bytes, png);
        assert!(generated.has_alpha_hint);
    }

    #[test]
    fn cli_models_returns_json_contract_and_redacts_problem_secrets() {
        let (port, server) = start_mock_server();
        let secret = "test-gemini-redact-value-0000";
        server.lock().unwrap().replies.push_back(MockReply::json(
            401,
            json!({
                "error": {
                    "message": format!("API key not valid: x-goog-api-key: {secret}")
                }
            }),
        ));

        let args: Vec<String> = [
            "models",
            "--provider",
            "gemini",
            "--base-url",
            &format!("http://127.0.0.1:{port}/v1beta"),
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
        let env = env_with(&[("GEMINI_API_KEY", secret)]);
        let res = run_cli(&args, &env);
        assert_eq!(res.code, 0, "stderr: {}", res.stderr);
        let parsed: ModelList = serde_json::from_str(res.stdout.trim()).unwrap();
        assert!(parsed.models.is_empty());
        assert_eq!(parsed.default, GEMINI_FALLBACK_MODEL);
        let problem = parsed.problem.expect("problem reported");
        assert!(!problem.contains(secret), "secret leaked: {problem}");
        assert!(
            problem.contains("[redacted]"),
            "expected redaction: {problem}"
        );
    }

    #[test]
    fn custom_requires_base_url_and_gemini_rejects_path_traversal_model() {
        let env = env_with(&[("GEMINI_API_KEY", "test-gemini-path-key-0000")]);
        let custom_err = generate_image(
            &GenerateRequest {
                provider: "custom".into(),
                model: Some("flux".into()),
                base_url: None,
                prompt: "fox".into(),
            },
            &env,
        )
        .unwrap_err();
        assert!(custom_err.contains("--base-url"), "got: {custom_err}");

        let gemini_err = generate_image(
            &GenerateRequest {
                provider: "gemini".into(),
                model: Some("../evil?key=1".into()),
                base_url: Some("http://127.0.0.1:9/v1beta".into()),
                prompt: "fox".into(),
            },
            &env,
        )
        .unwrap_err();
        assert!(
            gemini_err.contains("invalid Gemini model id"),
            "got: {gemini_err}"
        );
    }

    #[test]
    fn redirects_to_cleartext_non_loopback_and_api_redirects_are_refused() {
        let (port, server) = start_mock_server();
        let png = sample_rgba_png();
        {
            let mut s = server.lock().unwrap();
            // 1. Gemini API call receiving 302 must be refused without following (no x-goog-api-key leak).
            s.replies.push_back(MockReply::redirect(
                302,
                "http://evil.example.com/steal-key",
            ));
            // 2. Custom image URL download receiving 302 to cleartext non-loopback must be refused.
            s.replies.push_back(MockReply::json(
                200,
                json!({"data": [{"url": format!("http://127.0.0.1:{port}/redirect-bad")}]}),
            ));
            s.replies.push_back(MockReply::redirect(
                302,
                "http://cdn.example.com/unencrypted.png",
            ));
            // 3. Custom image URL download receiving 302 to loopback succeeds without auth header.
            s.replies.push_back(MockReply::json(
                200,
                json!({"data": [{"url": format!("http://127.0.0.1:{port}/redirect-ok")}]}),
            ));
            s.replies.push_back(MockReply::redirect(
                302,
                &format!("http://127.0.0.1:{port}/files/final.png"),
            ));
            s.replies
                .push_back(MockReply::binary(200, "image/png", png.clone()));
        }

        let gemini_env = env_with(&[("GEMINI_API_KEY", "test-gemini-redirect-0000")]);
        let api_err = generate_image(
            &GenerateRequest {
                provider: "gemini".into(),
                model: Some("gemini-nano-banana-3".into()),
                base_url: Some(format!("http://127.0.0.1:{port}/v1beta")),
                prompt: "owl".into(),
            },
            &gemini_env,
        )
        .unwrap_err();
        assert!(
            api_err.contains("302"),
            "expected 302 refusal, got: {api_err}"
        );
        assert!(
            !api_err.contains("test-gemini-redirect-0000"),
            "secret leaked: {api_err}"
        );

        let custom_env = env_with(&[("CUSTOM_IMAGE_API_KEY", "test-custom-redirect-0000")]);
        let dl_err = generate_image(
            &GenerateRequest {
                provider: "custom".into(),
                model: Some("flux".into()),
                base_url: Some(format!("http://127.0.0.1:{port}/v1")),
                prompt: "owl".into(),
            },
            &custom_env,
        )
        .unwrap_err();
        assert!(
            dl_err.contains("cleartext http://"),
            "expected cleartext refusal on 302 hop, got: {dl_err}"
        );

        let ok = generate_image(
            &GenerateRequest {
                provider: "custom".into(),
                model: Some("flux".into()),
                base_url: Some(format!("http://127.0.0.1:{port}/v1")),
                prompt: "owl".into(),
            },
            &custom_env,
        )
        .unwrap();
        assert_eq!(ok.bytes, png);
        let seen = &server.lock().unwrap().seen;
        let final_hop = seen.last().unwrap();
        assert_eq!(final_hop.path, "/files/final.png");
        assert!(
            !final_hop.headers.contains_key("authorization"),
            "redirect hop must never receive authorization header"
        );
    }

    #[test]
    fn omlx_base_url_normalizes_ipv6_and_wildcard_hosts() {
        for (raw, port, expected) in [
            ("0.0.0.0", 8000, "http://127.0.0.1:8000/v1"),
            ("::", 8000, "http://127.0.0.1:8000/v1"),
            ("[::]", 8000, "http://127.0.0.1:8000/v1"),
            ("::1", 8000, "http://[::1]:8000/v1"),
            ("[::1]", 8000, "http://[::1]:8000/v1"),
            ("127.0.0.1", 9000, "http://127.0.0.1:9000/v1"),
            ("localhost", 8000, "http://localhost:8000/v1"),
            ("", 8000, "http://127.0.0.1:8000/v1"),
        ] {
            let formatted = format_omlx_base_url(raw, port);
            assert_eq!(formatted, expected, "host={raw}");
            assert!(
                check_base_url("omlx", &formatted, false).is_ok(),
                "formatted URL should pass check_base_url: {formatted}"
            );
        }
    }
}
