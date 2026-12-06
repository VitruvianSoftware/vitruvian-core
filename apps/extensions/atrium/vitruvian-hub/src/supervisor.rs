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
const DISCOVER_TIMEOUT: Duration = Duration::from_secs(15);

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

#[derive(Clone, Debug)]
pub struct HubPreferences {
    pub default_display_ip: String,
    pub auto_cast: bool,
    pub lan_access: String,
    pub allow_marketplace: bool,
    pub show_island_status: bool,
}

impl Default for HubPreferences {
    fn default() -> Self {
        Self {
            default_display_ip: String::new(),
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
    pub casts: Vec<CastScreen>,
    pub discovered: Vec<DiscoveredDevice>,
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
        self.casts.iter().filter(|c| c.phase == "showing").count()
    }
}

pub enum SupervisorCmd {
    Start,
    Discover,
    Cast { ip: String, name: String },
    RecastAll,
    Uncast { ip: String },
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
        let snapshot = HubSnapshot {
            phase: if dry_run {
                HubPhase::DryRun
            } else {
                HubPhase::Provisioning("Preparing Vitruvian Hub…".to_string())
            },
            port: None,
            hub_url: None,
            admin_token: random_token_hex(),
            casts: Vec::new(),
            discovered: Vec::new(),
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
        let (token, prefs) = {
            let g = shared.lock().unwrap();
            (g.admin_token.clone(), g.prefs.clone())
        };
        match spawn_dashhub(&python, &upstream, &dashhub_data, &token, &prefs) {
            Ok(srv) => {
                if let Ok(mut g) = shared.lock() {
                    g.port = Some(srv.port);
                    g.hub_url = Some(srv.hub_url.clone());
                    g.phase = HubPhase::Ready;
                    g.last_notice = None;
                }
                refresh_cast_status(&srv, shared);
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
                    if let Ok(mut g) = shared.lock() {
                        if let Some(p) = evt.get("port").and_then(Value::as_u64) {
                            g.port = Some(p as u16);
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
            casts: vec![],
            discovered: vec![],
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
