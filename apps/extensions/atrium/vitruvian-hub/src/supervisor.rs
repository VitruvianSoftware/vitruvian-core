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

//! Background supervisor for the DashHub Python server (`--managed` mode),
//! keeping all provisioning, process management, mDNS discovery, and HTTP admin
//! calls completely off Atrium's 2-second JSON-RPC thread.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::http_local;
use crate::runtime::{self, RuntimeLayout};
use crate::sha256;

const CAST_POLL_EVERY: Duration = Duration::from_secs(5);
const READY_TIMEOUT: Duration = Duration::from_secs(20);
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const PHONE_HTTP_TIMEOUT: Duration = Duration::from_secs(2);
const DISCOVER_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_REMOTE_AGENT_URL: &str = "http://127.0.0.1:7411";
const HUB_CLIENT_FILE: &str = "hub-client.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubPhase {
    DryRun,
    Provisioning(String),
    Starting,
    Ready,
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CastScreen {
    pub ip: String,
    pub name: String,
    pub phase: String,
    pub page: bool,
    pub reachable: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredDevice {
    pub ip: String,
    pub name: String,
    pub model: String,
    pub screen: bool,
    pub touch: bool,
}

/// A screen waiting for the owner to let it answer Claude (the Claude questions
/// widget's pairing, `GET /p/claude_questions/screens`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenPairRequest {
    pub id: String,
    pub screen: String,
    pub code: String,
}

/// A screen the owner already let answer Claude.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedScreen {
    pub id: String,
    pub screen: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemotePhone {
    pub id: String,
    pub name: String,
    pub model: String,
    pub connected: bool,
    pub hub_active: bool,
}

impl RemotePhone {
    pub fn display_name(&self) -> &str {
        if !self.name.is_empty() {
            &self.name
        } else if !self.model.is_empty() {
            &self.model
        } else {
            &self.id
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubProfile {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct HubPreferences {
    pub default_display_ip: String,
    pub default_phone_profile: String,
    pub auto_cast: bool,
    pub lan_access: String,
    pub allow_marketplace: bool,
    pub show_island_status: bool,
}

impl Default for HubPreferences {
    fn default() -> Self {
        Self {
            default_display_ip: String::new(),
            default_phone_profile: String::new(),
            auto_cast: false,
            lan_access: "none".to_string(),
            allow_marketplace: false,
            show_island_status: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HubSnapshot {
    pub phase: HubPhase,
    pub port: Option<u16>,
    pub hub_url: Option<String>,
    pub admin_token: String,
    pub client_token: String,
    pub casts: Vec<CastScreen>,
    pub discovered: Vec<DiscoveredDevice>,
    pub remote_phones: Vec<RemotePhone>,
    pub profiles: Vec<HubProfile>,
    pub pair_requests: Vec<ScreenPairRequest>,
    pub paired_screens: Vec<PairedScreen>,
    pub last_notice: Option<String>,
    pub discovering: bool,
    pub log_path: PathBuf,
    pub prefs: HubPreferences,
}

impl HubSnapshot {
    pub fn editor_url(&self) -> Option<String> {
        let port = self.port?;
        if self.admin_token.is_empty() {
            Some(format!("http://127.0.0.1:{port}/edit"))
        } else {
            Some(format!(
                "http://127.0.0.1:{port}/edit?token={}",
                self.admin_token
            ))
        }
    }

    pub fn active_cast_count(&self) -> usize {
        let cast_count = self.casts.iter().filter(|c| c.phase == "showing").count();
        let phone_count = self.remote_phones.iter().filter(|p| p.hub_active).count();
        cast_count + phone_count
    }
}

pub enum SupervisorCmd {
    Start,
    Discover,
    Cast {
        ip: String,
        name: String,
    },
    CastPhone {
        device_id: String,
        name: String,
        show: String,
    },
    StopPhone {
        device_id: String,
        name: String,
    },
    /// Allow or refuse a screen asking to answer Claude.
    AnswerPair {
        id: String,
        screen: String,
        allow: bool,
    },
    /// Stop a paired screen answering Claude.
    ForgetScreen {
        id: String,
        screen: String,
    },
    RecastAll,
    Uncast {
        ip: String,
    },
    UncastAll,
    UpdatePrefs(HubPreferences),
    RepairRuntime,
    RestartServer,
    Shutdown,
}

pub fn is_dry_run(data_folder: &Path) -> bool {
    if std::env::var("VITRUVIAN_HUB_DRY_RUN").ok().as_deref() == Some("1") {
        return true;
    }
    if std::env::var("VITRUVIAN_HUB_LIVE").ok().as_deref() == Some("1") {
        return false;
    }
    !data_folder
        .to_string_lossy()
        .contains("Application Support")
}

pub fn resolve_upstream_dir() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("VITRUVIAN_HUB_UPSTREAM_DIR") {
        let p = PathBuf::from(raw);
        if p.join("server/dashhub").is_dir() {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let folder = exe.parent()?.parent()?;
    let candidate = folder.join("upstream");
    if candidate.join("server/dashhub").is_dir() {
        Some(candidate)
    } else {
        None
    }
}

fn random_token_hex() -> String {
    let mut buf = [0u8; 32];
    if let Ok(mut f) = File::open("/dev/urandom") {
        if f.read_exact(&mut buf).is_ok() {
            return sha256::bytes_to_hex(&buf);
        }
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    sha256::bytes(format!("vhub-{}-{now}", std::process::id()).as_bytes())
        .unwrap_or_else(|_| format!("vhub-{}-{now}", std::process::id()))
}

fn random_distinct_token_hex(other: &str) -> String {
    loop {
        let tok = random_token_hex();
        if tok != other {
            return tok;
        }
    }
}

pub fn hub_client_info_path(runtime_root: &Path) -> PathBuf {
    runtime_root.join(HUB_CLIENT_FILE)
}

pub fn write_hub_client_info(
    runtime_root: &Path,
    port: u16,
    client_token: &str,
) -> Result<PathBuf, String> {
    fs::create_dir_all(runtime_root).map_err(|e| format!("create runtime dir: {e}"))?;
    let target = hub_client_info_path(runtime_root);
    let tmp = runtime_root.join(format!(".hub-client.{}.tmp", std::process::id()));
    let body = serde_json::to_string(&json!({
        "port": port,
        "client_token": client_token,
    }))
    .map_err(|e| format!("serialize hub-client.json: {e}"))?;

    let mut opts = OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let write_res = (|| -> Result<(), String> {
        let mut file = opts
            .open(&tmp)
            .map_err(|e| format!("open temp hub-client.json: {e}"))?;
        file.write_all(body.as_bytes())
            .and_then(|()| file.write_all(b"\n"))
            .and_then(|()| file.sync_all())
            .map_err(|e| format!("write hub-client.json: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))
                .map_err(|e| format!("chmod hub-client.json: {e}"))?;
        }
        fs::rename(&tmp, &target).map_err(|e| format!("rename hub-client.json: {e}"))?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_res.map(|()| target)
}

pub fn remove_hub_client_info(runtime_root: &Path) {
    let _ = fs::remove_file(hub_client_info_path(runtime_root));
}

pub fn resolve_remote_agent_url() -> String {
    std::env::var("VITRUVIAN_REMOTE_AGENT_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_REMOTE_AGENT_URL.to_string())
}

fn push_unique_path(out: &mut Vec<PathBuf>, path: PathBuf) {
    if !out.contains(&path) {
        out.push(path);
    }
}

fn remote_door_extension_token_path(home: &Path) -> Option<PathBuf> {
    let door_path = home.join(".config/vitruvian-remote-agent/remote_door.json");
    let raw = fs::read_to_string(door_path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    if val.get("chosen").and_then(Value::as_str).map(str::trim) != Some("extension") {
        return None;
    }
    let data_folder = val
        .get("extension")
        .and_then(|ext| ext.get("data_folder"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(PathBuf::from(data_folder).join("config/token"))
}

/// Candidate token files for Vitruvian Remote, ordered from most specific to fallback.
pub fn remote_token_candidates(
    env_override: Option<&str>,
    home: Option<&Path>,
    data_folder: Option<&Path>,
) -> Vec<PathBuf> {
    if let Some(p) = env_override.map(str::trim).filter(|s| !s.is_empty()) {
        return vec![PathBuf::from(p)];
    }
    let mut out = Vec::new();
    if let Some(parent) = data_folder
        .and_then(Path::parent)
        .filter(|p| !p.as_os_str().is_empty())
    {
        push_unique_path(&mut out, parent.join("dev.vitruvian.remote/config/token"));
    }
    if let Some(h) = home {
        if let Some(door_token) = remote_door_extension_token_path(h) {
            push_unique_path(&mut out, door_token);
        }
        push_unique_path(
            &mut out,
            h.join("Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.remote/config/token"),
        );
        push_unique_path(
            &mut out,
            h.join("Library/Application Support/Vitruvian Atrium/ToolData/dev.vitruvian.remote/config/token"),
        );
        push_unique_path(
            &mut out,
            h.join(
                "Library/Application Support/Vitruvian/ToolData/dev.vitruvian.remote/config/token",
            ),
        );
        push_unique_path(&mut out, h.join(".config/vitruvian-remote-agent/token"));
    }
    out
}

pub fn discover_remote_token_in(
    env_override: Option<&str>,
    home: Option<&Path>,
    data_folder: Option<&Path>,
) -> Option<String> {
    for path in remote_token_candidates(env_override, home, data_folder) {
        if let Ok(raw) = fs::read_to_string(&path) {
            let trimmed = raw.trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

pub fn discover_remote_token(data_folder: Option<&Path>) -> Option<String> {
    let env_override = std::env::var("VITRUVIAN_REMOTE_TOKEN_FILE").ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    discover_remote_token_in(env_override.as_deref(), home.as_deref(), data_folder)
}

pub fn sanitize_lan_access(raw: &str) -> &'static str {
    match raw.trim() {
        "view" => "view",
        "control" => "control",
        _ => "none",
    }
}

pub fn is_valid_ipv4(ip: &str) -> bool {
    ip.trim().parse::<std::net::Ipv4Addr>().is_ok()
}

pub struct Supervisor {
    shared: Arc<Mutex<HubSnapshot>>,
    tx: Option<Sender<SupervisorCmd>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Supervisor {
    pub fn new(data_folder: PathBuf, initial_prefs: HubPreferences) -> Self {
        let dry_run = is_dry_run(&data_folder);
        let dashhub_data = data_folder.join("dashhub");
        let admin_token = random_token_hex();
        let client_token = random_distinct_token_hex(&admin_token);
        let snapshot = HubSnapshot {
            phase: if dry_run {
                HubPhase::DryRun
            } else {
                HubPhase::Provisioning("Preparing Vitruvian Hub…".to_string())
            },
            port: None,
            hub_url: None,
            admin_token,
            client_token,
            casts: Vec::new(),
            discovered: Vec::new(),
            remote_phones: Vec::new(),
            profiles: Vec::new(),
            pair_requests: Vec::new(),
            paired_screens: Vec::new(),
            last_notice: None,
            discovering: false,
            log_path: dashhub_data.join("dashhub.log"),
            prefs: initial_prefs,
        };
        let shared = Arc::new(Mutex::new(snapshot));
        if dry_run {
            return Self {
                shared,
                tx: None,
                worker: None,
            };
        }

        let (tx, rx) = mpsc::channel();
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("vitruvian-hub-supervisor".to_string())
            .spawn(move || run_worker(data_folder, worker_shared, rx))
            .ok();

        let _ = tx.send(SupervisorCmd::Start);
        Self {
            shared,
            tx: Some(tx),
            worker,
        }
    }

    pub fn snapshot(&self) -> HubSnapshot {
        self.shared
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    pub fn send(&self, cmd: SupervisorCmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    pub fn update_prefs_local(&self, prefs: HubPreferences) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.prefs = prefs.clone();
        }
        self.send(SupervisorCmd::UpdatePrefs(prefs));
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(SupervisorCmd::Shutdown);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

struct ChildServer {
    child: Child,
    port: u16,
    hub_url: String,
    token: String,
    client_token: String,
    marketplace: bool,
    stdout_rx: Receiver<Value>,
}

impl ChildServer {
    fn stop(mut self) {
        if let Some(mut stdin) = self.child.stdin.take() {
            let _ = stdin.write_all(b"quit\n");
            let _ = stdin.flush();
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn seed_dashhub_settings(dashhub_data: &Path, prefs: &HubPreferences) -> Result<(), String> {
    fs::create_dir_all(dashhub_data).map_err(|e| format!("create dashhub data dir: {e}"))?;
    let path = dashhub_data.join("settings.json");
    if path.exists() {
        return Ok(());
    }
    let seeded = json!({
        "hub_ip": "",
        "pc_ip": "auto",
        "port": 0,
        "language": "en",
        "onboarded": true,
        "autostart": false,
        "disabled": [],
        "opted": [],
        "clients": [],
        "others": sanitize_lan_access(&prefs.lan_access),
        "casts": [],
        "keyboard": "auto",
    });
    fs::write(
        &path,
        serde_json::to_string_pretty(&seeded).unwrap_or_else(|_| "{}".to_string()),
    )
    .map_err(|e| format!("seed dashhub settings: {e}"))
}

fn spawn_dashhub(
    python: &Path,
    upstream: &Path,
    dashhub_data: &Path,
    token: &str,
    client_token: &str,
    prefs: &HubPreferences,
) -> Result<ChildServer, String> {
    seed_dashhub_settings(dashhub_data, prefs)?;
    let stderr_stdio = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dashhub_data.join("dashhub-stderr.log"))
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    let server_dir = upstream.join("server");
    let mut child = Command::new(python)
        .args(["-m", "dashhub", "--managed", "--data"])
        .arg(dashhub_data)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONPATH", &server_dir)
        .env("DASHHUB_BUNDLE", upstream)
        .env("VITRUVIAN_HUB_ADMIN_TOKEN", token)
        .env("VITRUVIAN_HUB_CLIENT_TOKEN", client_token)
        .env(
            "VITRUVIAN_HUB_MARKETPLACE",
            if prefs.allow_marketplace { "1" } else { "0" },
        )
        .env("VITRUVIAN_HUB_AUTO_HOOKS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(stderr_stdio)
        .spawn()
        .map_err(|e| format!("spawn DashHub server: {e}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "missing stdout pipe".to_string())?;
    let (evt_tx, evt_rx) = mpsc::channel();
    thread::Builder::new()
        .name("dashhub-stdout".to_string())
        .spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if let Some(raw) = line.strip_prefix("DASHHUB ") {
                    if let Ok(val) = serde_json::from_str::<Value>(raw) {
                        let _ = evt_tx.send(val);
                    }
                }
            }
        })
        .map_err(|e| format!("spawn stdout reader: {e}"))?;

    let deadline = Instant::now() + READY_TIMEOUT;
    let mut ready_port = None;
    let mut ready_hub_url = None;
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "DashHub exited early ({status}); check dashhub.log"
            ));
        }
        match evt_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(evt) if evt.get("event").and_then(Value::as_str) == Some("ready") => {
                ready_port = evt.get("port").and_then(Value::as_u64).map(|p| p as u16);
                ready_hub_url = evt
                    .get("hub_url")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                break;
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let Some(port) = ready_port else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("DashHub did not become ready within 20s; check dashhub.log".to_string());
    };

    Ok(ChildServer {
        child,
        port,
        hub_url: ready_hub_url.unwrap_or_else(|| format!("http://127.0.0.1:{port}/")),
        token: token.to_string(),
        client_token: client_token.to_string(),
        marketplace: prefs.allow_marketplace,
        stdout_rx: evt_rx,
    })
}

fn set_phase(shared: &Arc<Mutex<HubSnapshot>>, phase: HubPhase) {
    if let Ok(mut g) = shared.lock() {
        g.phase = phase;
    }
}

fn parse_casts(val: &Value) -> Vec<CastScreen> {
    val.get("casts")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let ip = c.get("ip").and_then(Value::as_str)?.to_string();
                    let name = c
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&ip)
                        .to_string();
                    let phase = c
                        .get("phase")
                        .and_then(Value::as_str)
                        .unwrap_or("idle")
                        .to_string();
                    let page = c.get("page").and_then(Value::as_bool).unwrap_or(false);
                    let reachable = c.get("reachable").and_then(Value::as_bool).unwrap_or(true);
                    let error = c.get("error").and_then(Value::as_str).map(str::to_string);
                    Some(CastScreen {
                        ip,
                        name,
                        phase,
                        page,
                        reachable,
                        error,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_discovered(val: &Value) -> Vec<DiscoveredDevice> {
    val.get("devices")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|d| {
                    let ip = d.get("ip").and_then(Value::as_str)?.to_string();
                    let name = d.get("name").and_then(Value::as_str)?.to_string();
                    let model = d
                        .get("model")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let screen = d.get("screen").and_then(Value::as_bool).unwrap_or(false);
                    let touch = d.get("touch").and_then(Value::as_bool).unwrap_or(false);
                    Some(DiscoveredDevice {
                        ip,
                        name,
                        model,
                        screen,
                        touch,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Parses the Claude questions widget's `GET /p/claude_questions/screens`.
pub fn parse_screens(val: &Value) -> (Vec<ScreenPairRequest>, Vec<PairedScreen>) {
    let list = |key: &str| {
        val.get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let pending = list("pending")
        .iter()
        .filter_map(|p| {
            let (id, code) = (str_field(p, "id"), str_field(p, "code"));
            if id.is_empty() || code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(ScreenPairRequest {
                id,
                screen: str_field(p, "screen"),
                code,
            })
        })
        .collect();
    let paired = list("paired")
        .iter()
        .filter_map(|p| {
            let id = str_field(p, "id");
            (!id.is_empty()).then(|| PairedScreen {
                id,
                screen: str_field(p, "screen"),
            })
        })
        .collect();
    (pending, paired)
}

pub fn parse_remote_phones(val: &Value) -> Vec<RemotePhone> {
    val.get("devices")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|d| {
                    let connected = d.get("connected").and_then(Value::as_bool).unwrap_or(false);
                    if !connected {
                        return None;
                    }
                    let has_hub_cap = d
                        .get("capabilities")
                        .and_then(Value::as_array)
                        .is_some_and(|caps| caps.iter().any(|c| c.as_str() == Some("hub")));
                    let has_hub_tool =
                        d.get("tools")
                            .and_then(Value::as_array)
                            .is_some_and(|tools| {
                                tools.iter().any(|t| {
                                    t.as_str() == Some("hub.open")
                                        || t.get("name").and_then(Value::as_str) == Some("hub.open")
                                })
                            });
                    if !has_hub_cap && !has_hub_tool {
                        return None;
                    }
                    let id = d
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())?
                        .to_string();
                    let model = d
                        .get("model")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let name = d
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            if model.is_empty() {
                                id.clone()
                            } else {
                                model.clone()
                            }
                        });
                    let hub_active = d
                        .get("hub_active")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    Some(RemotePhone {
                        id,
                        name,
                        model,
                        connected,
                        hub_active,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_hub_profiles(val: &Value) -> Vec<HubProfile> {
    val.get("profiles")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let id = p
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())?
                        .to_string();
                    let name = p
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())?
                        .to_string();
                    Some(HubProfile { id, name })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn refresh_cast_status(srv: &ChildServer, shared: &Arc<Mutex<HubSnapshot>>) {
    if let Ok((200, val)) = http_local::request_json(
        srv.port,
        "GET",
        "/api/admin/cast",
        &srv.token,
        None,
        HTTP_TIMEOUT,
    ) {
        let casts = parse_casts(&val);
        if let Ok(mut g) = shared.lock() {
            g.casts = casts;
        }
    }
}

/// Screens waiting to answer Claude, and screens paired. A 404 (the widget is
/// off) clears both.
fn refresh_screens(srv: &ChildServer, shared: &Arc<Mutex<HubSnapshot>>) {
    let parsed = match http_local::request_json(
        srv.port,
        "GET",
        "/p/claude_questions/screens",
        &srv.token,
        None,
        HTTP_TIMEOUT,
    ) {
        Ok((200, val)) => parse_screens(&val),
        _ => (Vec::new(), Vec::new()),
    };
    if let Ok(mut g) = shared.lock() {
        (g.pair_requests, g.paired_screens) = parsed;
    }
}

fn screens_post(srv: &ChildServer, path: &str, body: &Value) -> Result<(), String> {
    match http_local::request_json(srv.port, "POST", path, &srv.token, Some(body), HTTP_TIMEOUT) {
        Ok((200, _)) => Ok(()),
        Ok((code, val)) => Err(val
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("HTTP {code}"))),
        Err(e) => Err(e),
    }
}

fn refresh_profiles(srv: &ChildServer, shared: &Arc<Mutex<HubSnapshot>>) {
    if let Ok((200, val)) = http_local::request_json(
        srv.port,
        "GET",
        "/api/client/meta",
        &srv.token,
        None,
        HTTP_TIMEOUT,
    ) {
        let profiles = parse_hub_profiles(&val);
        if let Ok(mut g) = shared.lock() {
            g.profiles = profiles;
        }
    }
}

pub fn refresh_remote_phones_from(
    base_url: &str,
    token: Option<&str>,
    shared: &Arc<Mutex<HubSnapshot>>,
) {
    let Some(tok) = token.filter(|t| !t.trim().is_empty()) else {
        if let Ok(mut g) = shared.lock() {
            g.remote_phones.clear();
        }
        return;
    };
    match http_local::request_url_json(
        base_url,
        "GET",
        "/v1/phone",
        Some(tok),
        None,
        PHONE_HTTP_TIMEOUT,
    ) {
        Ok((200, val)) => {
            let phones = parse_remote_phones(&val);
            if let Ok(mut g) = shared.lock() {
                g.remote_phones = phones;
            }
        }
        _ => {
            if let Ok(mut g) = shared.lock() {
                g.remote_phones.clear();
            }
        }
    }
}

fn refresh_remote_phones(shared: &Arc<Mutex<HubSnapshot>>, data_folder: Option<&Path>) {
    let tok = discover_remote_token(data_folder);
    let base_url = resolve_remote_agent_url();
    refresh_remote_phones_from(&base_url, tok.as_deref(), shared);
}

pub fn cast_phone_request(
    base_url: &str,
    token: &str,
    device_id: &str,
    action: &str,
    show: Option<&str>,
) -> Result<(), String> {
    let mut body = json!({
        "device_id": device_id,
        "action": action,
    });
    if let Some(s) = show.map(str::trim).filter(|s| !s.is_empty()) {
        body["show"] = json!(s);
    }
    let (code, val) = http_local::request_url_json(
        base_url,
        "POST",
        "/v1/phone/cast",
        Some(token),
        Some(&body),
        HTTP_TIMEOUT,
    )?;
    if code != 200 || !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        let err = val
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("phone cast failed");
        return Err(format!("HTTP {code}: {err}"));
    }
    Ok(())
}

fn run_discover_sync(srv: &ChildServer, shared: &Arc<Mutex<HubSnapshot>>) {
    if let Ok(mut g) = shared.lock() {
        g.discovering = true;
    }
    let res = http_local::request_json(
        srv.port,
        "GET",
        "/api/admin/discover",
        &srv.token,
        None,
        DISCOVER_TIMEOUT,
    );
    if let Ok(mut g) = shared.lock() {
        g.discovering = false;
        match res {
            Ok((200, val)) => {
                g.discovered = parse_discovered(&val);
                g.last_notice = Some(format!("Found {} Cast device(s)", g.discovered.len()));
            }
            Ok((code, _)) => {
                g.last_notice = Some(format!("Discovery failed (HTTP {code})"));
            }
            Err(e) => {
                g.last_notice = Some(format!("Discovery error: {e}"));
            }
        }
    }
}

fn ensure_cast_registered(srv: &ChildServer, ip: &str, name: &str) -> Result<(), String> {
    let (code, settings_view) = http_local::request_json(
        srv.port,
        "GET",
        "/api/admin/settings",
        &srv.token,
        None,
        HTTP_TIMEOUT,
    )?;
    if code != 200 {
        return Err(format!("GET /api/admin/settings returned HTTP {code}"));
    }
    let mut casts = settings_view
        .get("settings")
        .and_then(|s| s.get("casts"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let exists = casts
        .iter()
        .any(|c| c.get("ip").and_then(Value::as_str) == Some(ip));
    if !exists {
        casts.push(json!({
            "ip": ip,
            "name": if name.is_empty() { ip } else { name },
            "show": "",
        }));
        let (put_code, put_val) = http_local::request_json(
            srv.port,
            "PUT",
            "/api/admin/settings",
            &srv.token,
            Some(&json!({ "casts": casts })),
            HTTP_TIMEOUT,
        )?;
        if put_code != 200 {
            return Err(format!(
                "failed to register display {ip} (HTTP {put_code}: {put_val})"
            ));
        }
    }
    Ok(())
}

fn run_worker(data_folder: PathBuf, shared: Arc<Mutex<HubSnapshot>>, rx: Receiver<SupervisorCmd>) {
    let layout = RuntimeLayout::new(&data_folder);
    let dashhub_data = data_folder.join("dashhub");
    let mut server: Option<ChildServer> = None;
    let mut last_poll = Instant::now();
    let mut auto_cast_done = false;

    let start_all = |shared: &Arc<Mutex<HubSnapshot>>, server: &mut Option<ChildServer>| {
        remove_hub_client_info(&layout.root);
        if let Some(old) = server.take() {
            old.stop();
        }
        let Some(upstream) = resolve_upstream_dir() else {
            set_phase(
                shared,
                HubPhase::Error("Bundled DashHub upstream/ folder not found".to_string()),
            );
            return;
        };
        set_phase(
            shared,
            HubPhase::Provisioning("Checking Python 3.12 runtime…".to_string()),
        );
        let python = match runtime::ensure_provisioned(&layout, |msg| {
            set_phase(shared, HubPhase::Provisioning(msg.to_string()));
        }) {
            Ok(p) => p,
            Err(err) => {
                set_phase(shared, HubPhase::Error(err));
                return;
            }
        };

        set_phase(shared, HubPhase::Starting);
        let (token, client_token, prefs) = {
            let mut g = shared.lock().unwrap();
            let fresh_client_token = random_distinct_token_hex(&g.admin_token);
            g.client_token = fresh_client_token.clone();
            (g.admin_token.clone(), fresh_client_token, g.prefs.clone())
        };
        match spawn_dashhub(
            &python,
            &upstream,
            &dashhub_data,
            &token,
            &client_token,
            &prefs,
        ) {
            Ok(srv) => {
                let write_err =
                    write_hub_client_info(&layout.root, srv.port, &srv.client_token).err();
                if let Ok(mut g) = shared.lock() {
                    g.port = Some(srv.port);
                    g.hub_url = Some(srv.hub_url.clone());
                    g.phase = HubPhase::Ready;
                    g.last_notice = write_err.map(|e| format!("hub-client.json: {e}"));
                }
                refresh_cast_status(&srv, shared);
                refresh_profiles(&srv, shared);
                refresh_remote_phones(shared, Some(&data_folder));
                refresh_screens(&srv, shared);
                let needs_initial_discover = shared
                    .lock()
                    .map(|g| g.casts.is_empty() && g.discovered.is_empty())
                    .unwrap_or(false);
                if needs_initial_discover {
                    run_discover_sync(&srv, shared);
                }
                *server = Some(srv);
            }
            Err(err) => {
                remove_hub_client_info(&layout.root);
                set_phase(shared, HubPhase::Error(err));
            }
        }
    };

    loop {
        // Drain any pending stdout events / detect unexpected child exit.
        let mut crashed = false;
        if let Some(srv) = server.as_mut() {
            while let Ok(evt) = srv.stdout_rx.try_recv() {
                if evt.get("event").and_then(Value::as_str) == Some("ready") {
                    let new_port = evt.get("port").and_then(Value::as_u64).map(|p| p as u16);
                    if let Some(p) = new_port {
                        srv.port = p;
                        let _ = write_hub_client_info(&layout.root, p, &srv.client_token);
                    }
                    if let Ok(mut g) = shared.lock() {
                        if let Some(p) = new_port {
                            g.port = Some(p);
                        }
                        if let Some(u) = evt.get("hub_url").and_then(Value::as_str) {
                            g.hub_url = Some(u.to_string());
                        }
                    }
                }
            }
            if let Ok(Some(status)) = srv.child.try_wait() {
                set_phase(
                    &shared,
                    HubPhase::Error(format!("DashHub server stopped unexpectedly ({status})")),
                );
                crashed = true;
            }
        }
        if crashed {
            remove_hub_client_info(&layout.root);
            server = None;
        }

        if let Some(srv) = server.as_ref() {
            if !auto_cast_done {
                auto_cast_done = true;
                let prefs = shared.lock().unwrap().prefs.clone();
                if prefs.auto_cast && is_valid_ipv4(&prefs.default_display_ip) {
                    let ip = prefs.default_display_ip.trim().to_string();
                    if ensure_cast_registered(srv, &ip, "").is_ok() {
                        let _ = http_local::request_json(
                            srv.port,
                            "POST",
                            "/api/admin/cast",
                            &srv.token,
                            Some(&json!({ "ip": ip })),
                            HTTP_TIMEOUT,
                        );
                        refresh_cast_status(srv, &shared);
                    }
                }
            }
            if last_poll.elapsed() >= CAST_POLL_EVERY {
                refresh_cast_status(srv, &shared);
                refresh_profiles(srv, &shared);
                refresh_remote_phones(&shared, Some(&data_folder));
                refresh_screens(srv, &shared);
                last_poll = Instant::now();
            }
        }

        match rx.recv_timeout(Duration::from_millis(400)) {
            Ok(SupervisorCmd::Start) => {
                auto_cast_done = false;
                start_all(&shared, &mut server);
            }
            Ok(SupervisorCmd::RestartServer) => {
                auto_cast_done = false;
                start_all(&shared, &mut server);
            }
            Ok(SupervisorCmd::RepairRuntime) => {
                remove_hub_client_info(&layout.root);
                if let Some(old) = server.take() {
                    old.stop();
                }
                runtime::clear_runtime(&layout);
                auto_cast_done = false;
                start_all(&shared, &mut server);
            }
            Ok(SupervisorCmd::Discover) => {
                if let Some(srv) = server.as_ref() {
                    run_discover_sync(srv, &shared);
                }
            }
            Ok(SupervisorCmd::Cast { ip, name }) => {
                if let Some(srv) = server.as_ref() {
                    let outcome = ensure_cast_registered(srv, &ip, &name).and_then(|()| {
                        let (code, val) = http_local::request_json(
                            srv.port,
                            "POST",
                            "/api/admin/cast",
                            &srv.token,
                            Some(&json!({ "ip": ip })),
                            Duration::from_secs(20),
                        )?;
                        if code != 200 || !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                            let err = val
                                .get("error")
                                .and_then(Value::as_str)
                                .unwrap_or("cast failed");
                            return Err(err.to_string());
                        }
                        Ok(())
                    });
                    refresh_cast_status(srv, &shared);
                    if let Ok(mut g) = shared.lock() {
                        g.last_notice = Some(match outcome {
                            Ok(()) => format!("Casting dashboard to {ip}"),
                            Err(e) => format!("Cast failed: {e}"),
                        });
                    }
                }
            }
            Ok(SupervisorCmd::CastPhone {
                device_id,
                name,
                show,
            }) => {
                let display_name = if name.is_empty() {
                    device_id.clone()
                } else {
                    name
                };
                let outcome = match discover_remote_token(Some(&data_folder)) {
                    Some(tok) => {
                        let base_url = resolve_remote_agent_url();
                        cast_phone_request(&base_url, &tok, &device_id, "open", Some(&show))
                    }
                    None => Err("Vitruvian Remote pairing token not found".to_string()),
                };
                if outcome.is_ok() {
                    if let Ok(mut g) = shared.lock() {
                        if let Some(p) = g.remote_phones.iter_mut().find(|p| p.id == device_id) {
                            p.hub_active = true;
                        }
                    }
                    refresh_remote_phones(&shared, Some(&data_folder));
                }
                if let Ok(mut g) = shared.lock() {
                    g.last_notice = Some(match outcome {
                        Ok(()) => format!("Casting dashboard to {display_name}"),
                        Err(e) => format!("Phone cast failed: {e}"),
                    });
                }
            }
            Ok(SupervisorCmd::StopPhone { device_id, name }) => {
                let display_name = if name.is_empty() {
                    device_id.clone()
                } else {
                    name
                };
                let outcome = match discover_remote_token(Some(&data_folder)) {
                    Some(tok) => {
                        let base_url = resolve_remote_agent_url();
                        cast_phone_request(&base_url, &tok, &device_id, "close", None)
                    }
                    None => Err("Vitruvian Remote pairing token not found".to_string()),
                };
                if outcome.is_ok() {
                    if let Ok(mut g) = shared.lock() {
                        if let Some(p) = g.remote_phones.iter_mut().find(|p| p.id == device_id) {
                            p.hub_active = false;
                        }
                    }
                    refresh_remote_phones(&shared, Some(&data_folder));
                }
                if let Ok(mut g) = shared.lock() {
                    g.last_notice = Some(match outcome {
                        Ok(()) => format!("Stopped dashboard on {display_name}"),
                        Err(e) => format!("Stop phone cast failed: {e}"),
                    });
                }
            }
            Ok(SupervisorCmd::RecastAll) => {
                if let Some(srv) = server.as_ref() {
                    let _ = http_local::request_json(
                        srv.port,
                        "POST",
                        "/api/admin/cast",
                        &srv.token,
                        Some(&json!({ "action": "recast" })),
                        Duration::from_secs(20),
                    );
                    refresh_cast_status(srv, &shared);
                }
            }
            Ok(SupervisorCmd::Uncast { ip }) => {
                if let Some(srv) = server.as_ref() {
                    let _ = http_local::request_json(
                        srv.port,
                        "POST",
                        "/api/admin/cast",
                        &srv.token,
                        Some(&json!({ "ip": ip, "action": "uncast" })),
                        HTTP_TIMEOUT,
                    );
                    refresh_cast_status(srv, &shared);
                }
            }
            Ok(SupervisorCmd::AnswerPair { id, screen, allow }) => {
                if let Some(srv) = server.as_ref() {
                    let outcome = screens_post(
                        srv,
                        "/p/claude_questions/screens_answer",
                        &json!({ "id": id, "allow": allow }),
                    );
                    refresh_screens(srv, &shared);
                    if let Ok(mut g) = shared.lock() {
                        g.last_notice = Some(match outcome {
                            Ok(()) if allow => format!("{screen} can now answer Claude"),
                            Ok(()) => format!("Refused {screen}"),
                            Err(e) => format!("Pairing {screen} failed: {e}"),
                        });
                    }
                }
            }
            Ok(SupervisorCmd::ForgetScreen { id, screen }) => {
                if let Some(srv) = server.as_ref() {
                    let outcome = screens_post(
                        srv,
                        "/p/claude_questions/screens_forget",
                        &json!({ "id": id }),
                    );
                    refresh_screens(srv, &shared);
                    if let Ok(mut g) = shared.lock() {
                        g.last_notice = Some(match outcome {
                            Ok(()) => format!("{screen} can no longer answer Claude"),
                            Err(e) => format!("Forgetting {screen} failed: {e}"),
                        });
                    }
                }
            }
            Ok(SupervisorCmd::UncastAll) => {
                if let Some(srv) = server.as_ref() {
                    let _ = http_local::request_json(
                        srv.port,
                        "POST",
                        "/api/admin/cast",
                        &srv.token,
                        Some(&json!({ "action": "uncast" })),
                        HTTP_TIMEOUT,
                    );
                    refresh_cast_status(srv, &shared);
                }
            }
            Ok(SupervisorCmd::UpdatePrefs(prefs)) => {
                let restart_for_marketplace = server
                    .as_ref()
                    .map(|s| s.marketplace != prefs.allow_marketplace)
                    .unwrap_or(false);
                if let Some(srv) = server.as_ref() {
                    let _ = http_local::request_json(
                        srv.port,
                        "PUT",
                        "/api/admin/settings",
                        &srv.token,
                        Some(&json!({ "others": sanitize_lan_access(&prefs.lan_access) })),
                        HTTP_TIMEOUT,
                    );
                }
                if restart_for_marketplace {
                    start_all(&shared, &mut server);
                }
            }
            Ok(SupervisorCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                remove_hub_client_info(&layout.root);
                if let Some(old) = server.take() {
                    old.stop();
                }
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_screens_keeps_well_formed_requests_and_paired_screens() {
        let val = json!({
            "pending": [
                {"id": "a1b2c3", "screen": "Lake Office display", "code": "482917", "expires_at": "x"},
                {"id": "bad1", "screen": "Short code", "code": "4829"},
                {"id": "bad2", "screen": "Letters", "code": "48291x"},
                {"id": "", "screen": "No id", "code": "123456"}
            ],
            "paired": [
                {"id": "cast:192.168.1.20", "screen": "Lake Office display", "kind": "cast"},
                {"id": "", "screen": "No id"}
            ]
        });
        let (pending, paired) = parse_screens(&val);
        assert_eq!(
            pending,
            vec![ScreenPairRequest {
                id: "a1b2c3".into(),
                screen: "Lake Office display".into(),
                code: "482917".into()
            }]
        );
        assert_eq!(
            paired,
            vec![PairedScreen {
                id: "cast:192.168.1.20".into(),
                screen: "Lake Office display".into()
            }]
        );
        assert_eq!(parse_screens(&json!({})), (vec![], vec![]));
    }

    #[test]
    fn dry_run_triggers_outside_application_support() {
        assert!(is_dry_run(Path::new("/tmp/conformance-123")));
    }

    #[test]
    fn sanitize_lan_access_defaults_to_none() {
        assert_eq!(sanitize_lan_access("view"), "view");
        assert_eq!(sanitize_lan_access("control"), "control");
        assert_eq!(sanitize_lan_access("anything-else"), "none");
        assert_eq!(sanitize_lan_access(""), "none");
    }

    #[test]
    fn snapshot_editor_url_carries_token() {
        let snap = HubSnapshot {
            phase: HubPhase::Ready,
            port: Some(47732),
            hub_url: Some("http://192.168.86.23:47732/".to_string()),
            admin_token: "abc123".to_string(),
            client_token: "client456".to_string(),
            casts: vec![],
            discovered: vec![],
            remote_phones: vec![],
            profiles: vec![],
            pair_requests: vec![],
            paired_screens: vec![],
            last_notice: None,
            discovering: false,
            log_path: PathBuf::from("/tmp/dashhub.log"),
            prefs: HubPreferences::default(),
        };
        assert_eq!(
            snap.editor_url().as_deref(),
            Some("http://127.0.0.1:47732/edit?token=abc123")
        );
    }

    #[test]
    fn active_cast_count_includes_active_phones() {
        let snap = HubSnapshot {
            phase: HubPhase::Ready,
            port: Some(47732),
            hub_url: None,
            admin_token: "a".to_string(),
            client_token: "b".to_string(),
            casts: vec![CastScreen {
                ip: "192.168.1.10".to_string(),
                name: "Nest".to_string(),
                phase: "showing".to_string(),
                page: true,
                reachable: true,
                error: None,
            }],
            discovered: vec![],
            remote_phones: vec![
                RemotePhone {
                    id: "p1".to_string(),
                    name: "Pixel".to_string(),
                    model: "Pixel 9".to_string(),
                    connected: true,
                    hub_active: true,
                },
                RemotePhone {
                    id: "p2".to_string(),
                    name: "Spare".to_string(),
                    model: "Pixel 7".to_string(),
                    connected: true,
                    hub_active: false,
                },
            ],
            profiles: vec![],
            pair_requests: vec![],
            paired_screens: vec![],
            last_notice: None,
            discovering: false,
            log_path: PathBuf::from("/tmp/dashhub.log"),
            prefs: HubPreferences::default(),
        };
        assert_eq!(snap.active_cast_count(), 2);
    }

    #[test]
    fn write_and_remove_hub_client_json_has_0600_mode() {
        let tmp = std::env::temp_dir().join(format!("vhub-client-json-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let path = write_hub_client_info(&tmp, 47732, "tok-xyz").expect("write hub-client.json");
        assert!(path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let parsed: Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).expect("json");
        assert_eq!(parsed["port"], 47732);
        assert_eq!(parsed["client_token"], "tok-xyz");
        remove_hub_client_info(&tmp);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn remote_token_candidates_respect_override_and_fallbacks() {
        let override_cands = remote_token_candidates(
            Some("/tmp/custom-token"),
            Some(Path::new("/Users/test")),
            None,
        );
        assert_eq!(override_cands, vec![PathBuf::from("/tmp/custom-token")]);

        let default_cands = remote_token_candidates(None, Some(Path::new("/Users/test")), None);
        assert_eq!(
            default_cands,
            vec![
                PathBuf::from("/Users/test/Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.remote/config/token"),
                PathBuf::from("/Users/test/Library/Application Support/Vitruvian Atrium/ToolData/dev.vitruvian.remote/config/token"),
                PathBuf::from("/Users/test/Library/Application Support/Vitruvian/ToolData/dev.vitruvian.remote/config/token"),
                PathBuf::from("/Users/test/.config/vitruvian-remote-agent/token"),
            ]
        );
    }

    #[test]
    fn remote_token_candidates_include_sibling_and_remote_door_extension() {
        let tmp = std::env::temp_dir().join(format!("vhub-remote-door-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let door_dir = tmp.join(".config/vitruvian-remote-agent");
        fs::create_dir_all(&door_dir).unwrap();
        let ext_data = tmp.join("CustomAtrium/ToolData/dev.vitruvian.remote");
        fs::write(
            door_dir.join("remote_door.json"),
            json!({
                "version": 1,
                "chosen": "extension",
                "extension": {
                    "program": "/Applications/Vitruvian.app/Contents/Resources/Tools/dev.vitruvian.remote/bin/tool",
                    "data_folder": ext_data.to_string_lossy(),
                    "version": "1.0.0"
                }
            })
            .to_string(),
        )
        .unwrap();

        let hub_data =
            tmp.join("Library/Application Support/custom.bundle.id/ToolData/dev.vitruvian.hub");
        let cands = remote_token_candidates(None, Some(&tmp), Some(&hub_data));
        assert_eq!(
            cands,
            vec![
                tmp.join("Library/Application Support/custom.bundle.id/ToolData/dev.vitruvian.remote/config/token"),
                ext_data.join("config/token"),
                tmp.join("Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.remote/config/token"),
                tmp.join("Library/Application Support/Vitruvian Atrium/ToolData/dev.vitruvian.remote/config/token"),
                tmp.join("Library/Application Support/Vitruvian/ToolData/dev.vitruvian.remote/config/token"),
                tmp.join(".config/vitruvian-remote-agent/token"),
            ]
        );

        // When chosen is "app", remote_door extension path should not be included.
        fs::write(
            door_dir.join("remote_door.json"),
            json!({
                "version": 1,
                "chosen": "app",
                "extension": {
                    "data_folder": ext_data.to_string_lossy()
                }
            })
            .to_string(),
        )
        .unwrap();
        let app_cands = remote_token_candidates(None, Some(&tmp), None);
        assert!(!app_cands.contains(&ext_data.join("config/token")));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn discover_remote_token_prefers_bundle_id_and_sibling_over_stale_standalone() {
        let tmp = std::env::temp_dir().join(format!("vhub-remote-tok-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        let standalone_cfg = tmp.join(".config/vitruvian-remote-agent");
        fs::create_dir_all(&standalone_cfg).unwrap();
        fs::write(standalone_cfg.join("token"), "stale-standalone-token\n").unwrap();

        let bundle_tok_dir = tmp.join(
            "Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.remote/config",
        );
        fs::create_dir_all(&bundle_tok_dir).unwrap();
        fs::write(bundle_tok_dir.join("token"), "bundle-id-token\n").unwrap();

        assert_eq!(
            discover_remote_token_in(None, Some(&tmp), None).as_deref(),
            Some("bundle-id-token")
        );

        let door_dir = tmp.join(".config/vitruvian-remote-agent");
        let ext_data = tmp.join("DoorAtrium/ToolData/dev.vitruvian.remote");
        fs::create_dir_all(ext_data.join("config")).unwrap();
        fs::write(ext_data.join("config/token"), "door-extension-token\n").unwrap();
        fs::write(
            door_dir.join("remote_door.json"),
            json!({
                "chosen": "extension",
                "extension": {
                    "data_folder": ext_data.to_string_lossy()
                }
            })
            .to_string(),
        )
        .unwrap();

        assert_eq!(
            discover_remote_token_in(None, Some(&tmp), None).as_deref(),
            Some("door-extension-token")
        );

        let sibling_hub_data =
            tmp.join("Library/Application Support/org.example.atrium/ToolData/dev.vitruvian.hub");
        let sibling_tok_dir = tmp.join(
            "Library/Application Support/org.example.atrium/ToolData/dev.vitruvian.remote/config",
        );
        fs::create_dir_all(&sibling_tok_dir).unwrap();
        fs::write(sibling_tok_dir.join("token"), "sibling-token\n").unwrap();

        assert_eq!(
            discover_remote_token_in(None, Some(&tmp), Some(&sibling_hub_data)).as_deref(),
            Some("sibling-token")
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_remote_phones_filtering_hub_capabilities_and_connected() {
        let payload = json!({
            "devices": [
                {
                    "id": "dev-1",
                    "name": "Pixel 9 Pro",
                    "model": "Pixel 9 Pro",
                    "connected": true,
                    "hub_active": true,
                    "capabilities": ["a2ui", "hub"],
                    "tools": ["hub.open", "hub.close"]
                },
                {
                    "id": "dev-2",
                    "name": "Desk Phone",
                    "model": "Pixel 7",
                    "connected": true,
                    "hub_active": false,
                    "capabilities": ["a2ui"],
                    "tools": ["hub.open"]
                },
                {
                    "id": "dev-3",
                    "name": "Offline",
                    "model": "Pixel 8",
                    "connected": false,
                    "hub_active": false,
                    "capabilities": ["hub"],
                    "tools": ["hub.open"]
                },
                {
                    "id": "dev-4",
                    "name": "No Hub",
                    "model": "Pixel 6",
                    "connected": true,
                    "hub_active": false,
                    "capabilities": ["a2ui"],
                    "tools": ["screen.snapshot"]
                }
            ]
        });
        let phones = parse_remote_phones(&payload);
        assert_eq!(phones.len(), 2);
        assert_eq!(phones[0].id, "dev-1");
        assert!(phones[0].hub_active);
        assert_eq!(phones[1].id, "dev-2");
        assert!(!phones[1].hub_active);
    }

    #[test]
    fn refresh_and_cast_phone_talk_to_mock_macagent() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock macagent");
        let port = listener.local_addr().unwrap().port();
        let captured = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let captured_srv = Arc::clone(&captured);

        let handle = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().expect("accept");
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                let mut header_end = None;
                let mut content_len = 0usize;
                loop {
                    match stream.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&buf[..n]);
                            if header_end.is_none() {
                                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                                    header_end = Some(pos + 4);
                                    let head = String::from_utf8_lossy(&raw[..pos]);
                                    for line in head.lines() {
                                        if let Some((k, v)) = line.split_once(':') {
                                            if k.trim().eq_ignore_ascii_case("content-length") {
                                                content_len = v.trim().parse().unwrap_or(0);
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(end) = header_end {
                                if raw.len() >= end + content_len {
                                    break;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                let end = header_end.unwrap_or(raw.len());
                let req = String::from_utf8_lossy(&raw[..end]).to_string();
                let first_line = req.lines().next().unwrap_or("").to_string();
                let body = String::from_utf8_lossy(&raw[end..]).to_string();
                assert!(
                    req.contains("Authorization: Bearer test-remote-tok"),
                    "missing bearer auth: {req}"
                );
                captured_srv
                    .lock()
                    .unwrap()
                    .push((first_line.clone(), body));

                let resp_body = if first_line.starts_with("GET /v1/phone ") {
                    json!({
                        "devices": [{
                            "id": "pixel-9",
                            "name": "Pixel 9",
                            "model": "Pixel 9",
                            "connected": true,
                            "hub_active": false,
                            "capabilities": ["a2ui", "hub"],
                            "tools": ["hub.open", "hub.close"]
                        }]
                    })
                } else {
                    json!({ "ok": true, "device_id": "pixel-9" })
                };
                let body_str = resp_body.to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body_str.len(),
                    body_str
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });

        let shared = Arc::new(Mutex::new(HubSnapshot {
            phase: HubPhase::Ready,
            port: Some(47732),
            hub_url: None,
            admin_token: "a".to_string(),
            client_token: "c".to_string(),
            casts: vec![],
            discovered: vec![],
            remote_phones: vec![],
            profiles: vec![],
            pair_requests: vec![],
            paired_screens: vec![],
            last_notice: None,
            discovering: false,
            log_path: PathBuf::from("/tmp/dashhub.log"),
            prefs: HubPreferences::default(),
        }));
        let base_url = format!("http://127.0.0.1:{port}");
        refresh_remote_phones_from(&base_url, Some("test-remote-tok"), &shared);
        {
            let g = shared.lock().unwrap();
            assert_eq!(g.remote_phones.len(), 1);
            assert_eq!(g.remote_phones[0].id, "pixel-9");
            assert!(!g.remote_phones[0].hub_active);
        }

        cast_phone_request(
            &base_url,
            "test-remote-tok",
            "pixel-9",
            "open",
            Some("profile:work"),
        )
        .expect("cast open");
        cast_phone_request(&base_url, "test-remote-tok", "pixel-9", "close", None)
            .expect("cast close");
        handle.join().unwrap();

        let log = captured.lock().unwrap();
        assert_eq!(log.len(), 3);
        assert!(log[0].0.starts_with("GET /v1/phone "));
        assert!(log[1].0.starts_with("POST /v1/phone/cast "));
        let open_body: Value = serde_json::from_str(&log[1].1).unwrap();
        assert_eq!(open_body["device_id"], "pixel-9");
        assert_eq!(open_body["action"], "open");
        assert_eq!(open_body["show"], "profile:work");
        let close_body: Value = serde_json::from_str(&log[2].1).unwrap();
        assert_eq!(close_body["action"], "close");
        assert!(close_body.get("show").is_none());
    }

    #[test]
    fn parses_cast_and_discovery_payloads() {
        let cast_val = json!({
            "casts": [
                {"ip": "192.168.86.30", "name": "Kitchen Hub", "phase": "showing", "page": true, "reachable": true, "error": null}
            ]
        });
        let casts = parse_casts(&cast_val);
        assert_eq!(casts.len(), 1);
        assert_eq!(casts[0].name, "Kitchen Hub");
        assert_eq!(casts[0].phase, "showing");
        assert!(casts[0].page);

        let disc_val = json!({
            "devices": [
                {"ip": "192.168.86.30", "name": "Kitchen Hub", "model": "Google Nest Hub", "screen": true, "touch": true}
            ]
        });
        let devs = parse_discovered(&disc_val);
        assert_eq!(devs.len(), 1);
        assert!(devs[0].touch);
        assert!(devs[0].screen);
    }
}
