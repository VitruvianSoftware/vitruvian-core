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
// SPDX-License-Identifier: MIT

//! Credentials: a PagerDuty User API Token (`pdctl setup`) or OAuth 2.1 with
//! PKCE through the browser (`pdctl login`), discovered from the MCP
//! server's protected-resource metadata. Secrets are never printed or logged.

use crate::config::{self, Config, Credentials, OAuthTokens, Paths};
use crate::remote_mcp::http_agent;
use crate::util;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

/// The resolved `Authorization` header.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedAuth {
    pub mode: &'static str,
    pub header: String,
}

struct CredentialsLock(File);

impl Drop for CredentialsLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Exclusive cross-process lock around `credentials.json` reads/writes during
/// OAuth token refresh so concurrent `pdctl` processes (e.g. multiple agent
/// harnesses) do not double-spend a rotating refresh token.
fn lock_credentials(paths: &Paths) -> Result<CredentialsLock, String> {
    paths.ensure().map_err(|e| e.to_string())?;
    let mut opts = OpenOptions::new();
    opts.create(true).truncate(false).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let f = opts
        .open(paths.credentials_lock())
        .map_err(|e| format!("cannot open the credentials lock: {e}"))?;
    f.lock()
        .map_err(|e| format!("cannot lock credentials: {e}"))?;
    Ok(CredentialsLock(f))
}

fn needs_refresh(oauth: &OAuthTokens, now: u64) -> bool {
    oauth.expires_at != 0 && now + 60 >= oauth.expires_at
}

/// The `Authorization` header to use, refreshing an expiring OAuth token.
pub fn resolve(paths: &Paths, cfg: &Config) -> Result<Option<ResolvedAuth>, String> {
    let creds = Credentials::load(paths);
    if let Some(t) = &creds.api_token {
        return Ok(Some(ResolvedAuth {
            mode: "token",
            header: format!("Token token={t}"),
        }));
    }
    let Some(oauth) = creds.oauth else {
        return Ok(None);
    };
    if !needs_refresh(&oauth, util::now_secs()) {
        return Ok(Some(ResolvedAuth {
            mode: "oauth",
            header: format!("Bearer {}", oauth.access_token),
        }));
    }

    // Hold the cross-process lock across reload -> refresh -> save so only one
    // caller spends a rotating refresh token.
    let _lock = lock_credentials(paths)?;
    let creds = Credentials::load(paths);
    if let Some(t) = &creds.api_token {
        return Ok(Some(ResolvedAuth {
            mode: "token",
            header: format!("Token token={t}"),
        }));
    }
    let Some(oauth) = creds.oauth else {
        return Ok(None);
    };
    if !needs_refresh(&oauth, util::now_secs()) {
        return Ok(Some(ResolvedAuth {
            mode: "oauth",
            header: format!("Bearer {}", oauth.access_token),
        }));
    }
    let Some(refresh) = oauth.refresh_token.clone() else {
        return Err("the PagerDuty OAuth session expired: run `pdctl login`".to_string());
    };
    let fresh = refresh_tokens(cfg, &oauth, &refresh).map_err(|e| {
        format!("refreshing the PagerDuty OAuth session failed ({e}): run `pdctl login`")
    })?;
    // Only the stored file is rewritten; an env token never reaches it.
    let mut stored = Credentials::load_file(paths);
    stored.oauth = Some(fresh.clone());
    stored
        .save(paths)
        .map_err(|e| format!("saving refreshed credentials: {e}"))?;
    Ok(Some(ResolvedAuth {
        mode: "oauth",
        header: format!("Bearer {}", fresh.access_token),
    }))
}

/// A plausible User API Token: printable, no whitespace, sane length.
pub fn token_looks_valid(t: &str) -> bool {
    (10..=256).contains(&t.len()) && t.chars().all(|c| c.is_ascii_graphic())
}

/// Default localhost callback port for `pdctl login` so PagerDuty's static
/// redirect URI (`http://127.0.0.1:8765/callback`) matches across runs.
pub const DEFAULT_OAUTH_PORT: u16 = 8765;

/// Curated default scopes requested when PagerDuty's protected-resource
/// metadata advertises a broad catalog of scopes.
pub const DEFAULT_OAUTH_SCOPES: &[&str] = &[
    "incidents.read",
    "incidents.write",
    "services.read",
    "oncalls.read",
    "schedules.read",
    "users.read",
    "teams.read",
    "escalation_policies.read",
];

fn read_secret_input(prompt: &str, empty_err: &str) -> Result<String, String> {
    let stdin = std::io::stdin();
    let mut line = String::new();
    if stdin.is_terminal() {
        eprint!("{prompt}");
        let _ = std::io::stderr().flush();
        let echo_off = set_echo(false);
        let res = stdin.lock().read_line(&mut line);
        if echo_off {
            set_echo(true);
        }
        eprintln!();
        res.map_err(|e| e.to_string())?;
    } else {
        stdin
            .lock()
            .take(4096)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
    }
    let t = line.trim().to_string();
    if t.is_empty() {
        return Err(empty_err.to_string());
    }
    Ok(t)
}

/// Read a token from `PAGERDUTY_USER_API_TOKEN`, a hidden prompt on a
/// terminal, or the first line of piped stdin. Never from argv.
pub fn read_token() -> Result<String, String> {
    for var in ["PAGERDUTY_USER_API_TOKEN", "PAGERDUTY_API_TOKEN"] {
        if let Ok(t) = std::env::var(var) {
            if !t.trim().is_empty() {
                return Ok(t.trim().to_string());
            }
        }
    }
    read_secret_input(
        "PagerDuty API Token (input hidden; Integrations > API Access Keys > Create New API Key, or My Profile > User Settings > Create API User Token): ",
        "no token given",
    )
}

/// Read an OAuth client secret from `PAGERDUTY_OAUTH_CLIENT_SECRET`, a hidden
/// prompt on a terminal, or the first line of piped stdin. Never from argv.
pub fn read_client_secret() -> Result<String, String> {
    if let Ok(s) = std::env::var("PAGERDUTY_OAUTH_CLIENT_SECRET") {
        if !s.trim().is_empty() {
            return Ok(s.trim().to_string());
        }
    }
    read_secret_input(
        "PagerDuty OAuth Client Secret (input hidden): ",
        "no client secret given",
    )
}

fn set_echo(on: bool) -> bool {
    if !cfg!(unix) {
        return false;
    }
    std::process::Command::new("stty")
        .arg(if on { "echo" } else { "-echo" })
        .stdin(std::process::Stdio::inherit())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Store a User API Token (and the region). Clears any OAuth session so the
/// token is what is used.
pub fn save_token(paths: &Paths, token: &str, region: Option<&str>) -> Result<(), String> {
    if !token_looks_valid(token) {
        return Err("that does not look like a PagerDuty API token".to_string());
    }
    paths.ensure().map_err(|e| e.to_string())?;
    let mut cfg = Config::load_file(paths);
    if let Some(r) = region {
        cfg.region = config::normalize_region(r)
            .ok_or_else(|| format!("unknown region {r:?}: use us or eu"))?
            .to_string();
    }
    cfg.save(paths).map_err(|e| e.to_string())?;
    let _lock = lock_credentials(paths)?;
    let mut creds = Credentials::load_file(paths);
    creds.api_token = Some(token.to_string());
    creds.oauth = None;
    creds.save(paths).map_err(|e| e.to_string())
}

/// Forget every stored credential.
pub fn logout(paths: &Paths) -> Result<bool, String> {
    let _lock = lock_credentials(paths)?;
    let had = Credentials::load_file(paths).is_configured();
    Credentials::default()
        .save(paths)
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(paths.cache_file());
    Ok(had)
}

// ---------------------------------------------------------------------------
// OAuth 2.1 + PKCE

/// What discovery found.
#[derive(Debug, Clone, PartialEq)]
pub struct OAuthMetadata {
    pub resource: String,
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    pub scopes: Vec<String>,
}

/// `(verifier, S256 challenge)`.
pub fn pkce_pair() -> (String, String) {
    let verifier = util::random_token(32);
    (verifier.clone(), pkce_challenge(&verifier))
}

pub fn pkce_challenge(verifier: &str) -> String {
    util::b64url(&Sha256::digest(verifier.as_bytes()))
}

/// RFC 3986 unreserved-only percent-encoding.
pub fn pct(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn pct_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(b'%');
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Parse `a=1&b=2` into pairs.
pub fn parse_query(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (pct_decode(k), pct_decode(v))
        })
        .collect()
}

fn origin_and_path(url: &str) -> Option<(String, String)> {
    let scheme_end = url.find("://")? + 3;
    let rest = &url[scheme_end..];
    let path_start = rest.find('/').unwrap_or(rest.len());
    let origin = url[..scheme_end + path_start].to_string();
    let path = rest[path_start..]
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string();
    Some((origin, path))
}

fn get_json(agent: &ureq::Agent, url: &str) -> Option<Value> {
    if !config::endpoint_allowed(url) {
        return None;
    }
    let r = agent
        .get(url)
        .set("Accept", "application/json")
        .call()
        .ok()?;
    let text = r.into_string().ok()?;
    serde_json::from_str(&text).ok()
}

/// Discover the authorization server for an MCP endpoint (RFC 9728, then
/// RFC 8414 / OpenID discovery).
pub fn discover(endpoint: &str) -> Result<OAuthMetadata, String> {
    let agent = http_agent(endpoint.starts_with("http://"));
    let (origin, path) = origin_and_path(endpoint).ok_or("bad endpoint URL")?;
    let mut prm = None;
    for url in [
        format!("{origin}/.well-known/oauth-protected-resource{path}"),
        format!("{origin}/.well-known/oauth-protected-resource"),
    ] {
        if let Some(v) = get_json(&agent, &url) {
            prm = Some(v);
            break;
        }
    }
    let resource = prm
        .as_ref()
        .and_then(|p| util::str_field(p, "resource"))
        .unwrap_or(endpoint)
        .to_string();
    let issuer = prm
        .as_ref()
        .and_then(|p| p.get("authorization_servers"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or(&origin)
        .trim_end_matches('/')
        .to_string();
    let mut scopes: Vec<String> = prm
        .as_ref()
        .and_then(|p| p.get("scopes_supported"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let (iss_origin, iss_path) = origin_and_path(&issuer).ok_or("bad issuer URL")?;
    let candidates = [
        format!("{iss_origin}/.well-known/oauth-authorization-server{iss_path}"),
        format!("{iss_origin}/.well-known/openid-configuration{iss_path}"),
        format!("{issuer}/.well-known/openid-configuration"),
        format!("{iss_origin}/.well-known/oauth-authorization-server"),
    ];
    let meta = candidates
        .iter()
        .find_map(|u| get_json(&agent, u))
        .ok_or_else(|| format!("no OAuth authorization server metadata found for {issuer}"))?;
    let authorization_endpoint = util::str_field(&meta, "authorization_endpoint")
        .ok_or("authorization server metadata has no authorization_endpoint")?
        .to_string();
    let token_endpoint = util::str_field(&meta, "token_endpoint")
        .ok_or("authorization server metadata has no token_endpoint")?
        .to_string();
    for u in [&authorization_endpoint, &token_endpoint] {
        if !config::endpoint_allowed(u) {
            return Err(format!("refusing non-HTTPS OAuth endpoint {u}"));
        }
    }
    if scopes.is_empty() {
        scopes = meta
            .get("scopes_supported")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
    }
    Ok(OAuthMetadata {
        resource,
        issuer,
        authorization_endpoint,
        token_endpoint,
        registration_endpoint: util::str_field(&meta, "registration_endpoint").map(str::to_string),
        scopes,
    })
}

/// RFC 7591 dynamic client registration for a public (PKCE) client.
pub fn register_client(
    registration_endpoint: &str,
    redirect_uri: &str,
) -> Result<(String, Option<String>), String> {
    if !config::endpoint_allowed(registration_endpoint) {
        return Err(format!(
            "refusing non-HTTPS registration endpoint {registration_endpoint}"
        ));
    }
    let agent = http_agent(registration_endpoint.starts_with("http://"));
    let body = json!({
        "client_name": "pdctl (Vitruvian PagerDuty MCP)",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none"
    });
    let r = agent
        .post(registration_endpoint)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .send_string(&body.to_string())
        .map_err(|e| format!("client registration failed: {}", short_err(e)))?;
    let v: Value = serde_json::from_str(&r.into_string().unwrap_or_default())
        .map_err(|e| format!("client registration returned invalid JSON: {e}"))?;
    let id = util::str_field(&v, "client_id")
        .ok_or("client registration returned no client_id")?
        .to_string();
    Ok((id, util::str_field(&v, "client_secret").map(str::to_string)))
}

fn short_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, r) => {
            let body: String = r
                .into_string()
                .unwrap_or_default()
                .chars()
                .take(200)
                .collect();
            // Token endpoints can echo the code; never the stored secrets.
            format!("HTTP {code}: {body}")
        }
        ureq::Error::Transport(t) => t.to_string(),
    }
}

/// The browser URL for the authorization request.
pub fn authorize_url(
    meta: &OAuthMetadata,
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
) -> String {
    authorize_url_with_scopes(
        meta,
        client_id,
        redirect_uri,
        challenge,
        state,
        &meta.scopes,
    )
}

/// The browser URL for the authorization request with an explicit scope list.
pub fn authorize_url_with_scopes(
    meta: &OAuthMetadata,
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
    scopes: &[String],
) -> String {
    let sep = if meta.authorization_endpoint.contains('?') {
        '&'
    } else {
        '?'
    };
    let mut url = format!(
        "{}{sep}response_type=code&client_id={}&redirect_uri={}&code_challenge={}&code_challenge_method=S256&state={}&resource={}",
        meta.authorization_endpoint,
        pct(client_id),
        pct(redirect_uri),
        pct(challenge),
        pct(state),
        pct(&meta.resource)
    );
    if !scopes.is_empty() {
        url.push_str(&format!("&scope={}", pct(&scopes.join(" "))));
    }
    url
}

fn token_request(token_endpoint: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    if !config::endpoint_allowed(token_endpoint) {
        return Err(format!(
            "refusing non-HTTPS token endpoint {token_endpoint}"
        ));
    }
    let agent = http_agent(token_endpoint.starts_with("http://"));
    let r = agent
        .post(token_endpoint)
        .set("Accept", "application/json")
        .send_form(form)
        .map_err(|e| format!("token request failed: {}", short_err(e)))?;
    let v: Value = serde_json::from_str(&r.into_string().unwrap_or_default())
        .map_err(|e| format!("token endpoint returned invalid JSON: {e}"))?;
    if util::str_field(&v, "access_token").is_none() {
        return Err(format!(
            "token endpoint returned no access_token ({})",
            util::str_field(&v, "error").unwrap_or("unknown error")
        ));
    }
    Ok(v)
}

fn tokens_from(v: &Value, base: &OAuthTokens) -> OAuthTokens {
    let expires_in = v.get("expires_in").and_then(Value::as_u64).unwrap_or(0);
    OAuthTokens {
        access_token: util::str_field(v, "access_token")
            .unwrap_or_default()
            .to_string(),
        refresh_token: util::str_field(v, "refresh_token")
            .map(str::to_string)
            .or_else(|| base.refresh_token.clone()),
        expires_at: if expires_in > 0 {
            util::now_secs() + expires_in
        } else {
            0
        },
        token_endpoint: base.token_endpoint.clone(),
        client_id: base.client_id.clone(),
        client_secret: base.client_secret.clone(),
        resource: base.resource.clone(),
    }
}

/// Exchange a refresh token.
pub fn refresh_tokens(
    _cfg: &Config,
    oauth: &OAuthTokens,
    refresh: &str,
) -> Result<OAuthTokens, String> {
    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh),
        ("client_id", &oauth.client_id),
    ];
    if let Some(s) = &oauth.client_secret {
        form.push(("client_secret", s));
    }
    if let Some(r) = &oauth.resource {
        form.push(("resource", r));
    }
    let v = token_request(&oauth.token_endpoint, &form)?;
    Ok(tokens_from(&v, oauth))
}

/// Options for `pdctl login`.
pub struct LoginOptions {
    pub port: u16,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub scopes: Option<Vec<String>>,
    pub timeout: Duration,
}

impl Default for LoginOptions {
    fn default() -> Self {
        Self {
            port: DEFAULT_OAUTH_PORT,
            client_id: None,
            client_secret: None,
            scopes: None,
            timeout: Duration::from_secs(300),
        }
    }
}

fn select_scopes(opts: &LoginOptions, cfg: &Config, meta: &OAuthMetadata) -> Vec<String> {
    if let Some(s) = &opts.scopes {
        return s.clone();
    }
    if let Some(s) = &cfg.oauth_scopes {
        return s.clone();
    }
    if meta.scopes.len() > 10 {
        let curated: Vec<String> = meta
            .scopes
            .iter()
            .filter(|s| DEFAULT_OAUTH_SCOPES.contains(&s.as_str()))
            .cloned()
            .collect();
        if !curated.is_empty() {
            return curated;
        }
    }
    meta.scopes.clone()
}

/// The browser flow. `open` receives the authorization URL (it opens a
/// browser, or a test drives the redirect itself).
pub fn login(
    paths: &Paths,
    cfg: &Config,
    opts: &LoginOptions,
    open: &dyn Fn(&str),
) -> Result<OAuthTokens, String> {
    let endpoint = cfg.endpoint();
    let meta = discover(&endpoint)?;
    let listener = TcpListener::bind(("127.0.0.1", opts.port))
        .map_err(|e| format!("cannot listen on 127.0.0.1:{}: {e}", opts.port))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let (client_id, client_secret) = match opts
        .client_id
        .clone()
        .or_else(|| cfg.oauth_client_id.clone())
    {
        Some(id) => (id, opts.client_secret.clone()),
        None => match &meta.registration_endpoint {
            Some(reg) => register_client(reg, &redirect_uri)?,
            None => {
                return Err(format!(
                    "PagerDuty's MCP authorization server does not support dynamic client registration. Register a Scoped OAuth app in PagerDuty (Integrations > Developer Tools > App Registration) with redirect URI http://127.0.0.1:{DEFAULT_OAUTH_PORT}/callback, then run `pdctl login --client-id <ID>` (or use `pdctl setup --token`)."
                ))
            }
        },
    };
    let scopes = select_scopes(opts, cfg, &meta);
    let (verifier, challenge) = pkce_pair();
    let state = util::random_token(24);
    let url = authorize_url_with_scopes(
        &meta,
        &client_id,
        &redirect_uri,
        &challenge,
        &state,
        &scopes,
    );
    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    let expected_state = state.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut line = String::new();
            let mut reader = BufReader::new(match stream.try_clone() {
                Ok(s) => s,
                Err(_) => continue,
            });
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let target = line.split_whitespace().nth(1).unwrap_or("").to_string();
            let Some(query) = target.strip_prefix("/callback?") else {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            };
            let params = parse_query(query);
            let get = |k: &str| params.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
            let outcome = if let Some(err) = get("error") {
                Err(format!("authorization was refused: {err}"))
            } else if get("state").as_deref() != Some(expected_state.as_str()) {
                Err("the OAuth state did not match; try `pdctl login` again".to_string())
            } else if let Some(code) = get("code") {
                Ok(code)
            } else {
                Err("the callback carried no code".to_string())
            };
            let page = if outcome.is_ok() {
                "<!doctype html><title>pdctl</title><p>PagerDuty is connected. You can close this tab.</p>"
            } else {
                "<!doctype html><title>pdctl</title><p>PagerDuty login failed. Return to the terminal.</p>"
            };
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                    page.len()
                )
                .as_bytes(),
            );
            let _ = tx.send(outcome);
            return;
        }
    });
    open(&url);
    let code = rx
        .recv_timeout(opts.timeout)
        .map_err(|_| "timed out waiting for the browser login".to_string())??;
    let base = OAuthTokens {
        access_token: String::new(),
        refresh_token: None,
        expires_at: 0,
        token_endpoint: meta.token_endpoint.clone(),
        client_id: client_id.clone(),
        client_secret: client_secret.clone(),
        resource: Some(meta.resource.clone()),
    };
    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &redirect_uri),
        ("client_id", &client_id),
        ("code_verifier", &verifier),
        ("resource", &meta.resource),
    ];
    if let Some(s) = &client_secret {
        form.push(("client_secret", s));
    }
    let v = token_request(&meta.token_endpoint, &form)?;
    let tokens = tokens_from(&v, &base);
    paths.ensure().map_err(|e| e.to_string())?;
    {
        let _lock = lock_credentials(paths)?;
        let mut creds = Credentials::load_file(paths);
        creds.oauth = Some(tokens.clone());
        creds.api_token = None;
        creds.save(paths).map_err(|e| e.to_string())?;
    }
    if opts.client_id.is_some()
        || opts.scopes.is_some()
        || (opts.port != 0 && opts.port != DEFAULT_OAUTH_PORT)
    {
        let mut stored_cfg = Config::load_file(paths);
        if opts.client_id.is_some() {
            stored_cfg.oauth_client_id = Some(client_id);
        }
        if opts.port != 0 {
            stored_cfg.oauth_port = Some(opts.port);
        }
        if let Some(s) = &opts.scopes {
            stored_cfg.oauth_scopes = Some(s.clone());
        }
        stored_cfg.save(paths).map_err(|e| e.to_string())?;
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote_mcp::mock;
    use crate::util::testutil::temp_dir;
    use std::sync::{Arc, Mutex};

    #[test]
    fn pkce_challenge_is_base64url_sha256() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mJ92K1PrWZH9mq9jvXaEqzOO5mLKXw"),
            "vSqjTVz0sLR8C8Pbh0EKluDBQUkdlrWmDjJaeyQF2jQ"
        );
        let (v, c) = pkce_pair();
        assert!(v.len() >= 43);
        assert_eq!(pkce_challenge(&v), c);
    }

    #[test]
    fn query_round_trip() {
        let q = parse_query("code=a%2Fb&state=x+y&empty=");
        assert_eq!(q[0], ("code".into(), "a/b".into()));
        assert_eq!(q[1], ("state".into(), "x y".into()));
        assert_eq!(pct("a b/c"), "a%20b%2Fc");
    }

    #[test]
    fn token_auth_resolves_without_network() {
        let dir = temp_dir("auth-token");
        let paths = Paths::at(dir.join("home"));
        let fake = "u+0123456789abcdef"; // not a real token
        save_token(&paths, fake, Some("eu")).unwrap();
        let cfg = Config::load_file(&paths);
        assert_eq!(cfg.region, "eu");
        let r = resolve(&paths, &cfg).unwrap().unwrap();
        assert_eq!(r.mode, "token");
        assert_eq!(r.header, format!("Token token={fake}"));
        assert!(save_token(&paths, "bad token", None).is_err());
        assert!(logout(&paths).unwrap());
        assert!(resolve(&paths, &cfg).unwrap().is_none());
    }

    fn oauth_server(codes: Arc<Mutex<Vec<String>>>) -> mock::Server {
        let base = Arc::new(Mutex::new(String::new()));
        let base2 = base.clone();
        let server = mock::start(Arc::new(move |req: &mock::Request| {
            let b = base2.lock().unwrap().clone();
            let json = |v: Value| mock::Response {
                status: 200,
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: v.to_string(),
            };
            match req.path.as_str() {
                "/.well-known/oauth-protected-resource/mcp" => json(json!({
                    "resource": format!("{b}/mcp"),
                    "authorization_servers": [format!("{b}/as")],
                    "scopes_supported": ["read", "write"]
                })),
                "/.well-known/oauth-authorization-server/as" => json(json!({
                    "issuer": format!("{b}/as"),
                    "authorization_endpoint": format!("{b}/as/authorize"),
                    "token_endpoint": format!("{b}/as/token"),
                    "registration_endpoint": format!("{b}/as/register")
                })),
                "/as/register" => json(json!({"client_id": "dyn-client"})),
                "/as/token" => {
                    codes.lock().unwrap().push(req.body.clone());
                    if req.body.contains("grant_type=refresh_token") {
                        json(json!({"access_token": "at-2", "expires_in": 3600}))
                    } else {
                        json(
                            json!({"access_token": "at-1", "refresh_token": "rt-1", "expires_in": 1}),
                        )
                    }
                }
                _ => mock::Response {
                    status: 404,
                    headers: vec![],
                    body: String::new(),
                },
            }
        }));
        *base.lock().unwrap() = server.url.clone();
        server
    }

    #[test]
    fn full_pkce_login_and_refresh_against_a_mock_server() {
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let server = oauth_server(bodies.clone());
        let dir = temp_dir("auth-oauth");
        let paths = Paths::at(dir.join("home"));
        let cfg = Config {
            endpoint: Some(format!("{}/mcp", server.url)),
            ..Config::default()
        };
        let meta = discover(&cfg.endpoint()).unwrap();
        assert_eq!(meta.token_endpoint, format!("{}/as/token", server.url));
        assert_eq!(meta.scopes, vec!["read", "write"]);

        let seen_url = Arc::new(Mutex::new(String::new()));
        let seen = seen_url.clone();
        let browser = move |url: &str| {
            *seen.lock().unwrap() = url.to_string();
            let q = url.split_once('?').unwrap().1;
            let p = parse_query(q);
            let get = |k: &str| p.iter().find(|(a, _)| a == k).unwrap().1.clone();
            let redirect = get("redirect_uri");
            let state = get("state");
            let target = format!("{redirect}?code=the-code&state={}", pct(&state));
            std::thread::spawn(move || {
                let _ = ureq::get(&target).call();
            });
        };
        let tokens = login(
            &paths,
            &cfg,
            &LoginOptions {
                port: 0,
                ..Default::default()
            },
            &browser,
        )
        .unwrap();
        assert_eq!(tokens.access_token, "at-1");
        assert_eq!(tokens.client_id, "dyn-client");
        let url = seen_url.lock().unwrap().clone();
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("resource="));
        let exchange = bodies.lock().unwrap()[0].clone();
        assert!(exchange.contains("code_verifier="));
        assert!(exchange.contains("code=the-code"));

        // expires_in=1, so the next resolve refreshes.
        let r = resolve(&paths, &cfg).unwrap().unwrap();
        assert_eq!(r.mode, "oauth");
        assert_eq!(r.header, "Bearer at-2");
        let stored = Credentials::load_file(&paths).oauth.unwrap();
        assert_eq!(stored.refresh_token.as_deref(), Some("rt-1"));
    }

    #[test]
    fn login_rejects_a_forged_state() {
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let server = oauth_server(bodies);
        let dir = temp_dir("auth-state");
        let paths = Paths::at(dir.join("home"));
        let cfg = Config {
            endpoint: Some(format!("{}/mcp", server.url)),
            ..Config::default()
        };
        let browser = |url: &str| {
            let q = url.split_once('?').unwrap().1;
            let p = parse_query(q);
            let redirect = p
                .iter()
                .find(|(a, _)| a == "redirect_uri")
                .unwrap()
                .1
                .clone();
            let target = format!("{redirect}?code=x&state=forged");
            std::thread::spawn(move || {
                let _ = ureq::get(&target).call();
            });
        };
        let err = login(
            &paths,
            &cfg,
            &LoginOptions {
                port: 0,
                ..Default::default()
            },
            &browser,
        )
        .unwrap_err();
        assert!(err.contains("state"));
        assert!(!Credentials::load_file(&paths).is_configured());
    }

    #[test]
    fn curated_scopes_filter_large_catalogs_and_confidential_secret_is_sent() {
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let server = oauth_server(bodies.clone());
        let dir = temp_dir("auth-confidential");
        let paths = Paths::at(dir.join("home"));
        let cfg = Config {
            endpoint: Some(format!("{}/mcp", server.url)),
            ..Config::default()
        };
        let mut big_scopes: Vec<String> = (0..25).map(|i| format!("extra.scope.{i}")).collect();
        big_scopes.push("incidents.read".into());
        big_scopes.push("incidents.write".into());
        let meta = OAuthMetadata {
            resource: cfg.endpoint(),
            issuer: server.url.clone(),
            authorization_endpoint: format!("{}/as/auth", server.url),
            token_endpoint: format!("{}/as/token", server.url),
            registration_endpoint: None,
            scopes: big_scopes,
        };
        let opts = LoginOptions {
            port: 0,
            client_id: Some("cid-123".into()),
            client_secret: Some("csec-xyz".into()),
            ..Default::default()
        };
        let selected = select_scopes(&opts, &cfg, &meta);
        assert_eq!(selected, vec!["incidents.read", "incidents.write"]);

        let browser = |url: &str| {
            let q = url.split_once('?').unwrap().1;
            let p = parse_query(q);
            let get = |k: &str| p.iter().find(|(a, _)| a == k).unwrap().1.clone();
            let redirect = get("redirect_uri");
            let state = get("state");
            let target = format!("{redirect}?code=conf-code&state={}", pct(&state));
            std::thread::spawn(move || {
                let _ = ureq::get(&target).call();
            });
        };
        let tokens = login(&paths, &cfg, &opts, &browser).unwrap();
        assert_eq!(tokens.client_id, "cid-123");
        assert_eq!(tokens.client_secret.as_deref(), Some("csec-xyz"));
        let exchange = bodies.lock().unwrap()[0].clone();
        assert!(exchange.contains("client_secret=csec-xyz"));
        assert_eq!(
            Config::load_file(&paths).oauth_client_id.as_deref(),
            Some("cid-123")
        );
    }

    #[test]
    fn concurrent_refresh_spends_the_refresh_token_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Barrier;

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_srv = calls.clone();
        let server = mock::start(Arc::new(move |req: &mock::Request| {
            if req.path != "/as/token" {
                return mock::Response {
                    status: 404,
                    headers: vec![],
                    body: String::new(),
                };
            }
            let n = calls_srv.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(50));
            if n == 0 && req.body.contains("refresh_token=rt-1") {
                mock::Response {
                    status: 200,
                    headers: vec![("Content-Type".into(), "application/json".into())],
                    body: json!({
                        "access_token": "at-2",
                        "refresh_token": "rt-2",
                        "expires_in": 3600
                    })
                    .to_string(),
                }
            } else {
                mock::Response {
                    status: 400,
                    headers: vec![("Content-Type".into(), "application/json".into())],
                    body: json!({"error": "invalid_grant"}).to_string(),
                }
            }
        }));

        let dir = temp_dir("auth-conc-refresh");
        let paths = Arc::new(Paths::at(dir.join("home")));
        let cfg = Arc::new(Config {
            endpoint: Some(format!("{}/mcp", server.url)),
            ..Config::default()
        });
        Credentials {
            api_token: None,
            oauth: Some(OAuthTokens {
                access_token: "at-1".into(),
                refresh_token: Some("rt-1".into()),
                expires_at: 1,
                token_endpoint: format!("{}/as/token", server.url),
                client_id: "dyn-client".into(),
                client_secret: None,
                resource: Some(format!("{}/mcp", server.url)),
            }),
        }
        .save(&paths)
        .unwrap();

        let barrier = Arc::new(Barrier::new(6));
        let handles: Vec<_> = (0..6)
            .map(|_| {
                let p = paths.clone();
                let c = cfg.clone();
                let b = barrier.clone();
                std::thread::spawn(move || {
                    b.wait();
                    resolve(&p, &c)
                })
            })
            .collect();

        for h in handles {
            let resolved = h.join().unwrap().unwrap().unwrap();
            assert_eq!(resolved.mode, "oauth");
            assert_eq!(resolved.header, "Bearer at-2");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let stored = Credentials::load_file(&paths).oauth.unwrap();
        assert_eq!(stored.access_token, "at-2");
        assert_eq!(stored.refresh_token.as_deref(), Some("rt-2"));
    }
}
