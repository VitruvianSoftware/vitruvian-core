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

//! Vitruvian Telemetry extension (`dev.vitruvian.telemetry`).
//!
//! Native Rust Protocol 2 extension for Vitruvian Atrium that embeds
//! `antigravity_telemetry_lib` to tail Antigravity, `agy`, and Claude Code
//! session transcripts and export OTLP metrics & traces in the background —
//! replacing the legacy Python `session_exporter.py` LaunchAgent without its
//! native heap leak or log spam.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use antigravity_telemetry_lib::cli::{
    detect_launch_agent_installed, detect_legacy_python_exporter, retire_launch_agent,
};
use antigravity_telemetry_lib::session_exporter::{
    AdaptiveScanSchedule, ExportBackoff, ServiceStats, StatsSnapshot, TranscriptScanner,
    DEFAULT_ACTIVE_GRACE_SECS, DEFAULT_ACTIVE_SCAN_SECS, DEFAULT_IDLE_SCAN_SECS,
};
use antigravity_telemetry_lib::sys;
use antigravity_telemetry_lib::telemetry_hook::{get_hostname, DEFAULT_ENDPOINT};
use serde_json::{Map, Value};
use vitruvian_tool_kit::{
    button, divider, features, field, heading, row, section, status, text, toggle, tree, App,
    Panel, PanelAnswer, PanelEvent, StatusOptions, Tool, ToolError, UiBlock, UiTree,
};

const VERSION: &str = "0.1.0";
const HEARTBEAT_BASE_SECS: f64 = 10.0;
const HEARTBEAT_MAX_SECS: f64 = 300.0;

#[derive(Clone, Debug, PartialEq, Eq)]
enum ConnectionHealth {
    Starting,
    Connected,
    Unreachable(String),
    Paused,
}

#[derive(Clone, Debug)]
struct WorkerShared {
    endpoint: String,
    enabled: bool,
    stop: bool,
    force_scan: bool,
    force_backfill: bool,
    health: ConnectionHealth,
    exports_succeeded: u64,
    exports_failed: u64,
    last_export_epoch_secs: Option<f64>,
    snapshot: StatsSnapshot,
}

impl WorkerShared {
    fn new(endpoint: String, enabled: bool) -> Self {
        Self {
            endpoint: endpoint.clone(),
            enabled,
            stop: false,
            force_scan: false,
            force_backfill: false,
            health: if enabled {
                ConnectionHealth::Starting
            } else {
                ConnectionHealth::Paused
            },
            exports_succeeded: 0,
            exports_failed: 0,
            last_export_epoch_secs: None,
            snapshot: StatsSnapshot {
                host: get_hostname(),
                endpoint,
                ..StatsSnapshot::default()
            },
        }
    }
}

struct WorkerHandle {
    shared: Arc<(Mutex<WorkerShared>, Condvar)>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    fn spawn(endpoint: String, enabled: bool) -> Self {
        let shared = Arc::new((
            Mutex::new(WorkerShared::new(endpoint, enabled)),
            Condvar::new(),
        ));
        let bg = Arc::clone(&shared);
        let join = thread::Builder::new()
            .name("vitruvian-telemetry-exporter".to_string())
            .spawn(move || run_worker_loop(bg))
            .ok();
        Self { shared, join }
    }

    fn update_config(&self, endpoint: &str, enabled: bool) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            let changed = guard.endpoint != endpoint || guard.enabled != enabled;
            guard.endpoint = endpoint.to_string();
            guard.enabled = enabled;
            if !enabled {
                guard.health = ConnectionHealth::Paused;
            } else if changed {
                guard.force_scan = true;
            }
            if changed {
                cvar.notify_all();
            }
        }
    }

    fn trigger_export(&self, backfill: bool) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            if backfill {
                guard.force_backfill = true;
            } else {
                guard.force_scan = true;
            }
            cvar.notify_all();
        }
    }

    fn read_state(&self) -> WorkerShared {
        let (lock, _) = &*self.shared;
        lock.lock()
            .map(|g| g.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    fn stop_and_join(&mut self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.stop = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

fn run_worker_loop(shared: Arc<(Mutex<WorkerShared>, Condvar)>) {
    let (initial_endpoint, initial_enabled) = {
        let (lock, _) = &*shared;
        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
        (g.endpoint.clone(), g.enabled)
    };

    let mut scanner = TranscriptScanner::new(None, None, None, &initial_endpoint, None);
    let mut backoff = ExportBackoff::new(HEARTBEAT_BASE_SECS, HEARTBEAT_MAX_SECS);
    let mut schedule = AdaptiveScanSchedule::new(
        DEFAULT_ACTIVE_SCAN_SECS,
        DEFAULT_IDLE_SCAN_SECS,
        DEFAULT_ACTIVE_GRACE_SECS,
    );
    let mut last_heartbeat = 0.0_f64;

    // Initial backfill populates cumulative counters immediately.
    if initial_enabled {
        scanner.scan_antigravity(true);
        scanner.scan_claude(true);
        let snap = scanner.snapshot();
        let res = scanner.dispatch_cumulative_state_checked();
        let now = sys::now_secs();
        scanner.save_state_if_dirty();
        record_dispatch_outcome(&shared, &mut backoff, snap, res, now);
        schedule.note_activity(now);
        last_heartbeat = now;
    }

    loop {
        let (stop, enabled, endpoint, force_scan, force_backfill) = {
            let (lock, cvar) = &*shared;
            let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
            if !g.stop && !g.force_scan && !g.force_backfill {
                if !g.enabled {
                    g = cvar.wait(g).unwrap_or_else(|e| e.into_inner());
                } else {
                    let wait =
                        Duration::from_secs_f64(schedule.next_interval_secs(sys::now_secs()));
                    let (guard, _) = cvar
                        .wait_timeout(g, wait)
                        .unwrap_or_else(|e| e.into_inner());
                    g = guard;
                }
            }
            let out = (
                g.stop,
                g.enabled,
                g.endpoint.clone(),
                g.force_scan,
                g.force_backfill,
            );
            g.force_scan = false;
            g.force_backfill = false;
            out
        };

        if stop {
            break;
        }

        if scanner.endpoint != endpoint {
            scanner.endpoint = endpoint.trim_end_matches('/').to_string();
            backoff = ExportBackoff::new(HEARTBEAT_BASE_SECS, HEARTBEAT_MAX_SECS);
            last_heartbeat = 0.0;
        }

        if !enabled && !force_scan && !force_backfill {
            continue;
        }

        let new_events = if force_backfill {
            let ag = scanner.scan_antigravity(true);
            let cc = scanner.scan_claude(true);
            ag + cc
        } else {
            let ag = scanner.scan_antigravity(false);
            let cc = scanner.scan_claude(false);
            ag + cc
        };

        let dirty_before_dispatch = scanner.is_state_dirty();
        let now = sys::now_secs();
        let heartbeat_due = now - last_heartbeat >= backoff.current_interval_secs();
        if force_backfill || force_scan || new_events > 0 || heartbeat_due {
            let snap = scanner.snapshot();
            let res = scanner.dispatch_cumulative_state_checked();
            scanner.save_state_if_dirty();
            record_dispatch_outcome(&shared, &mut backoff, snap, res, now);
            last_heartbeat = now;
        } else if dirty_before_dispatch {
            scanner.save_state_if_dirty();
        }
        schedule.record_scan(
            force_backfill || force_scan || new_events > 0 || dirty_before_dispatch,
            now,
        );
    }
}

fn record_dispatch_outcome(
    shared: &Arc<(Mutex<WorkerShared>, Condvar)>,
    backoff: &mut ExportBackoff,
    snapshot: StatsSnapshot,
    res: antigravity_telemetry_lib::session_exporter::DispatchResult,
    now: f64,
) {
    let endpoint = snapshot.endpoint.clone();
    let (lock, _) = &**shared;
    let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
    g.snapshot = snapshot;
    g.last_export_epoch_secs = Some(now);
    if let Some(err) = res.last_error {
        if let Some(line) = backoff.record_failure(&endpoint, &err, now) {
            eprintln!("{}", line);
        }
        g.exports_failed = g.exports_failed.saturating_add(1);
        g.health = if g.enabled {
            ConnectionHealth::Unreachable(err)
        } else {
            ConnectionHealth::Paused
        };
    } else {
        if let Some(line) = backoff.record_success() {
            eprintln!("{}", line);
        }
        g.exports_succeeded = g.exports_succeeded.saturating_add(1);
        g.health = if g.enabled {
            ConnectionHealth::Connected
        } else {
            ConnectionHealth::Paused
        };
    }
}

/// Validates an HTTP(S) OTLP collector URL.
fn is_valid_endpoint(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_whitespace() || (c as u32) < 32)
    {
        return false;
    }
    let rest = if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host_port = rest.split('/').next().unwrap_or("");
    !host_port.is_empty() && !host_port.starts_with(':')
}

fn format_compact(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.1}B", n as f64 / 1_000_000_000.0)
    } else if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn refusal_ok<T>(result: Result<T, ToolError>) -> Result<Option<T>, ToolError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(ToolError::App(_)) => Ok(None),
        Err(other) => Err(other),
    }
}

fn notify_safe(app: &mut App<'_>, icon: &str, message: &str) -> Result<(), ToolError> {
    refusal_ok(app.notify().hud(message, icon)).map(|_| ())
}

struct TelemetryState {
    endpoint: String,
    enabled: bool,
    show_island_status: bool,
    dry_run: bool,
    legacy_detected: bool,
    legacy_retired_note: Option<String>,
    worker: Option<WorkerHandle>,
    dry_snapshot: StatsSnapshot,
    dry_exports: u64,
}

impl TelemetryState {
    fn new() -> Self {
        let dry_snapshot = StatsSnapshot {
            host: "dry-run-host".to_string(),
            endpoint: DEFAULT_ENDPOINT.to_string(),
            total_sessions: 4,
            active_sessions: 1,
            total_turns: 42,
            total_tool_calls: 85,
            total_subagents: 3,
            total_tokens: 1_250_000,
            services: vec![
                ServiceStats {
                    service: "agy".to_string(),
                    sessions: 2,
                    active_sessions: 1,
                    turns: 24,
                    tool_calls: 50,
                    subagents: 2,
                    tokens_input: 108_000,
                    tokens_output: 8_400,
                    tokens_cached: 768_000,
                    tokens_thinking: 15_600,
                },
                ServiceStats {
                    service: "claude-code".to_string(),
                    sessions: 2,
                    active_sessions: 0,
                    turns: 18,
                    tool_calls: 35,
                    subagents: 1,
                    tokens_input: 90_000,
                    tokens_output: 10_000,
                    tokens_cached: 240_000,
                    tokens_thinking: 10_000,
                },
            ],
        };
        Self {
            endpoint: DEFAULT_ENDPOINT.to_string(),
            enabled: true,
            show_island_status: true,
            dry_run: true,
            legacy_detected: false,
            legacy_retired_note: None,
            worker: None,
            dry_snapshot,
            dry_exports: 1,
        }
    }

    /// Live only inside the installed app's data folder, or with
    /// `VITRUVIAN_TELEMETRY_LIVE=1`; elsewhere (the conformance script, unit
    /// tests) it runs dry without touching disk transcripts or the network.
    fn set_dry_run_for(&mut self, data_folder: &str) {
        self.dry_run = !data_folder.contains("Application Support")
            && std::env::var("VITRUVIAN_TELEMETRY_LIVE").ok().as_deref() != Some("1");
    }

    fn load_preferences(&mut self, app: &mut App<'_>) {
        let folder = app.data_folder().to_string_lossy().into_owned();
        self.set_dry_run_for(&folder);
        if let Ok(Value::String(ep)) = app.storage().get("endpoint") {
            let ep = ep.trim().trim_end_matches('/');
            if is_valid_endpoint(ep) {
                self.endpoint = ep.to_string();
                self.dry_snapshot.endpoint = self.endpoint.clone();
            }
        }
        if let Ok(Value::Bool(on)) = app.storage().get("enabled") {
            self.enabled = on;
        }
        if let Ok(Value::Bool(show)) = app.storage().get("showIslandStatus") {
            self.show_island_status = show;
        }
    }

    fn start_live(&mut self, app: &mut App<'_>) {
        if self.dry_run {
            return;
        }
        // Automatically retire the legacy leaking Python LaunchAgent if still
        // present so Atrium nodes self-heal on launch.
        if detect_legacy_python_exporter() {
            let (changed, actions) = retire_launch_agent(true);
            if changed {
                let summary = actions.join("; ");
                app.log(&format!(
                    "Retired legacy Python telemetry daemon: {summary}"
                ));
                self.legacy_retired_note = Some(summary);
            }
        }
        self.legacy_detected = detect_launch_agent_installed() || detect_legacy_python_exporter();
        if self.worker.is_none() {
            self.worker = Some(WorkerHandle::spawn(self.endpoint.clone(), self.enabled));
        }
    }

    fn current_view(&self) -> (ConnectionHealth, StatsSnapshot, u64, u64) {
        if let Some(worker) = &self.worker {
            let w = worker.read_state();
            (w.health, w.snapshot, w.exports_succeeded, w.exports_failed)
        } else {
            let health = if self.enabled {
                ConnectionHealth::Connected
            } else {
                ConnectionHealth::Paused
            };
            (health, self.dry_snapshot.clone(), self.dry_exports, 0)
        }
    }

    fn trigger_export(&mut self, backfill: bool) {
        if let Some(worker) = &self.worker {
            worker.trigger_export(backfill);
        } else {
            self.dry_exports = self.dry_exports.saturating_add(1);
        }
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if let Some(worker) = &self.worker {
            worker.update_config(&self.endpoint, self.enabled);
        }
    }

    fn set_endpoint(&mut self, endpoint: &str) {
        let clean = endpoint.trim().trim_end_matches('/').to_string();
        if !is_valid_endpoint(&clean) {
            return;
        }
        self.endpoint = clean.clone();
        self.dry_snapshot.endpoint = clean;
        if let Some(worker) = &self.worker {
            worker.update_config(&self.endpoint, self.enabled);
        }
    }

    fn retire_legacy(&mut self, app: &mut App<'_>) -> bool {
        if self.dry_run {
            self.legacy_detected = false;
            return false;
        }
        let (changed, actions) = retire_launch_agent(true);
        self.legacy_detected = detect_launch_agent_installed() || detect_legacy_python_exporter();
        if changed {
            let summary = actions.join("; ");
            app.log(&format!("Retired legacy daemon: {summary}"));
            self.legacy_retired_note = Some(summary);
        }
        changed
    }

    fn sync_status(&self, app: &mut App<'_>) -> Result<bool, ToolError> {
        let (health, snap, _, _) = self.current_view();
        let sent = if !self.show_island_status || !self.enabled {
            app.ui().status(status::NONE, None, None)
        } else {
            let (kind, text_label, short) = match &health {
                ConnectionHealth::Connected => (
                    status::OK,
                    format!(
                        "Telemetry: {} active • {} tokens",
                        snap.active_sessions,
                        format_compact(snap.total_tokens)
                    ),
                    "OTEL",
                ),
                ConnectionHealth::Starting => (
                    status::BUSY,
                    "Telemetry: starting exporter…".to_string(),
                    "OTEL",
                ),
                ConnectionHealth::Unreachable(_) => (
                    status::ATTENTION,
                    format!("Telemetry: collector unreachable ({})", self.endpoint),
                    "OTEL!",
                ),
                ConnectionHealth::Paused => {
                    return match app.ui().status(status::NONE, None, None) {
                        Err(ToolError::App(_)) => Ok(false),
                        other => other,
                    };
                }
            };
            let activity = if app.supports(features::STATUS_ACTIVITY) {
                Some(short.into())
            } else {
                None
            };
            app.ui().status_with(
                kind,
                StatusOptions {
                    text: Some(text_label.into()),
                    activity,
                    ..StatusOptions::default()
                },
            )
        };
        match sent {
            Err(ToolError::App(refusal)) => {
                app.log(&format!("status refused: {refusal}"));
                Ok(false)
            }
            other => other,
        }
    }

    fn page(&self) -> UiTree {
        let (health, snap, ok_count, err_count) = self.current_view();
        let (status_title, status_trailing, status_icon) = match &health {
            ConnectionHealth::Connected => (
                format!("{} ({} exports)", self.endpoint, ok_count),
                "Streaming",
                "checkmark.circle.fill",
            ),
            ConnectionHealth::Starting => (
                format!("Connecting to {}", self.endpoint),
                "Starting",
                "arrow.triangle.2.circlepath",
            ),
            ConnectionHealth::Unreachable(err) => (
                format!("Collector unreachable: {err}"),
                "Retrying",
                "exclamationmark.triangle.fill",
            ),
            ConnectionHealth::Paused => (
                format!("Paused ({})", self.endpoint),
                "Paused",
                "pause.circle",
            ),
        };

        let mut blocks: Vec<UiBlock> = vec![
            heading("Agent Telemetry (Rust)").into(),
            row("OTLP Collector")
                .subtitle(status_title)
                .icon(status_icon)
                .trailing(status_trailing)
                .into(),
            row("Tracked Activity")
                .subtitle(format!(
                    "{} sessions ({} active) • {} turns • {} tools",
                    snap.total_sessions,
                    snap.active_sessions,
                    snap.total_turns,
                    snap.total_tool_calls
                ))
                .icon("waveform.path.ecg")
                .trailing(format!("{} tok", format_compact(snap.total_tokens)))
                .into(),
        ];

        for svc in &snap.services {
            blocks.push(
                row(svc.service.as_str())
                    .subtitle(format!(
                        "{} sessions ({} active) • {} turns • {} tools",
                        svc.sessions, svc.active_sessions, svc.turns, svc.tool_calls
                    ))
                    .trailing(format!("{} tok", format_compact(svc.total_tokens())))
                    .into(),
            );
        }

        if err_count > 0 {
            blocks.push(
                text(format!(
                    "Exports: {} succeeded, {} failed (exponential backoff active)",
                    ok_count, err_count
                ))
                .style("caption")
                .into(),
            );
        }

        blocks.push(divider().into());
        blocks.push(button("exportNow", "Export Now").style("prominent").into());
        blocks.push(button("backfill", "Backfill All Transcripts").into());
        blocks.push(
            button(
                "toggleEnabled",
                if self.enabled {
                    "Pause Background Export"
                } else {
                    "Resume Background Export"
                },
            )
            .into(),
        );
        if self.legacy_detected {
            blocks.push(button("retireLegacy", "Retire Legacy LaunchAgent").into());
        }
        UiTree {
            blocks,
            scroll_to_bottom: None,
            header: None,
            footer: None,
        }
    }

    fn settings(&self, app: &App<'_>) -> UiTree {
        let help_island =
            "Shows an OTEL status indicator on the closed island while background export is enabled.";
        let help_endpoint =
            "OTLP/HTTP collector base URL (metrics posted to /v1/metrics, traces to /v1/traces).";
        if !app.supports(features::SECTIONS) {
            return tree![
                field("endpoint")
                    .title("OTLP Collector Endpoint")
                    .value(self.endpoint.as_str())
                    .placeholder(DEFAULT_ENDPOINT),
                toggle(
                    "enabled",
                    "Enable background telemetry export",
                    self.enabled
                ),
                toggle(
                    "showIslandStatus",
                    "Show telemetry status on closed island",
                    self.show_island_status
                ),
                text(help_island).style("caption"),
                button("retireLegacy", "Retire Legacy Python LaunchAgent"),
            ];
        }
        tree![
            section("Collector"),
            field("endpoint")
                .title("OTLP Collector Endpoint")
                .value(self.endpoint.as_str())
                .placeholder(DEFAULT_ENDPOINT)
                .help(help_endpoint),
            toggle(
                "enabled",
                "Enable background telemetry export",
                self.enabled
            )
            .help("Tails Antigravity, agy, and Claude Code transcripts in native Rust."),
            section("Dynamic Island"),
            toggle(
                "showIslandStatus",
                "Show telemetry status on closed island",
                self.show_island_status
            )
            .help(help_island),
            section("Migration"),
            button("retireLegacy", "Retire Legacy Python LaunchAgent"),
        ]
    }
}

type SharedState = Rc<RefCell<TelemetryState>>;

fn island_event(
    app: &mut App<'_>,
    state: &mut TelemetryState,
    event: &PanelEvent,
) -> Result<PanelAnswer, ToolError> {
    match event.block.as_deref() {
        Some("exportNow") => {
            state.trigger_export(false);
            state.sync_status(app)?;
            notify_safe(app, "arrow.up.circle", "Triggered telemetry export")?;
        }
        Some("backfill") => {
            state.trigger_export(true);
            state.sync_status(app)?;
            notify_safe(
                app,
                "clock.arrow.circlepath",
                "Started full transcript backfill",
            )?;
        }
        Some("toggleEnabled") => {
            let next = !state.enabled;
            state.set_enabled(next);
            refusal_ok(app.storage().set("enabled", next))?;
            state.sync_status(app)?;
            notify_safe(
                app,
                if next { "play.circle" } else { "pause.circle" },
                if next {
                    "Resumed telemetry export"
                } else {
                    "Paused telemetry export"
                },
            )?;
        }
        Some("retireLegacy") => {
            let changed = state.retire_legacy(app);
            notify_safe(
                app,
                "trash",
                if changed {
                    "Retired legacy telemetry LaunchAgent"
                } else {
                    "No legacy telemetry LaunchAgent found"
                },
            )?;
        }
        _ => return Ok(PanelAnswer::Keep),
    }
    Ok(PanelAnswer::Page(state.page()))
}

fn settings_event(
    app: &mut App<'_>,
    state: &mut TelemetryState,
    event: &PanelEvent,
) -> Result<PanelAnswer, ToolError> {
    match (event.block.as_deref(), event.text(), event.is_on()) {
        (Some("endpoint"), Some(raw), _) => {
            let clean = raw.trim().trim_end_matches('/');
            if is_valid_endpoint(clean) {
                state.set_endpoint(clean);
                refusal_ok(app.storage().set("endpoint", clean))?;
                state.sync_status(app)?;
            } else {
                notify_safe(
                    app,
                    "exclamationmark.triangle",
                    "Endpoint must be a valid http(s):// URL",
                )?;
            }
        }
        (Some("enabled"), _, Some(on)) => {
            state.set_enabled(on);
            refusal_ok(app.storage().set("enabled", on))?;
            state.sync_status(app)?;
        }
        (Some("showIslandStatus"), _, Some(on)) => {
            state.show_island_status = on;
            refusal_ok(app.storage().set("showIslandStatus", on))?;
            state.sync_status(app)?;
        }
        (Some("retireLegacy"), _, _) => {
            let changed = state.retire_legacy(app);
            notify_safe(
                app,
                "trash",
                if changed {
                    "Retired legacy telemetry LaunchAgent"
                } else {
                    "No legacy telemetry LaunchAgent found"
                },
            )?;
        }
        _ => return Ok(PanelAnswer::Keep),
    }
    Ok(PanelAnswer::Page(state.settings(app)))
}

fn on_start(app: &mut App<'_>, state: &mut TelemetryState) {
    state.load_preferences(app);
    state.start_live(app);
    let _ = state.sync_status(app);
}

fn on_preferences_changed(
    app: &mut App<'_>,
    state: &mut TelemetryState,
    values: &Map<String, Value>,
) {
    if let Some(Value::String(ep)) = values.get("endpoint") {
        state.set_endpoint(ep);
    }
    if let Some(Value::Bool(on)) = values.get("enabled") {
        state.set_enabled(*on);
    }
    if let Some(Value::Bool(show)) = values.get("showIslandStatus") {
        state.show_island_status = *show;
    }
    let _ = state.sync_status(app);
}

fn after_command(
    app: &mut App<'_>,
    state: &TelemetryState,
    island: &Panel,
) -> Result<(), ToolError> {
    state.sync_status(app)?;
    let page = state.page();
    island.render(app, &page);
    Ok(())
}

fn register(tool: &mut Tool, state: SharedState) {
    let island = {
        let (open_st, event_st) = (state.clone(), state.clone());
        tool.panel(
            "telemetry",
            move |app, _panel| {
                let st = open_st.borrow();
                st.sync_status(app)?;
                Ok(Some(st.page()))
            },
            move |app, _panel, event| island_event(app, &mut event_st.borrow_mut(), &event),
        )
    };

    {
        let (open_st, event_st) = (state.clone(), state.clone());
        tool.panel(
            "settings",
            move |app, _panel| Ok(Some(open_st.borrow().settings(app))),
            move |app, _panel, event| settings_event(app, &mut event_st.borrow_mut(), &event),
        );
    }

    {
        let (st, island) = (state.clone(), island.clone());
        tool.command("exportNow", move |app| {
            let mut st = st.borrow_mut();
            st.trigger_export(false);
            notify_safe(app, "arrow.up.circle", "Triggered telemetry export")?;
            after_command(app, &st, &island)
        });
    }
    {
        let (st, island) = (state.clone(), island.clone());
        tool.command("backfill", move |app| {
            let mut st = st.borrow_mut();
            st.trigger_export(true);
            notify_safe(
                app,
                "clock.arrow.circlepath",
                "Started full transcript backfill",
            )?;
            after_command(app, &st, &island)
        });
    }
    {
        let (st, island) = (state.clone(), island.clone());
        tool.command("toggleEnabled", move |app| {
            let mut st = st.borrow_mut();
            let next = !st.enabled;
            st.set_enabled(next);
            refusal_ok(app.storage().set("enabled", next))?;
            notify_safe(
                app,
                if next { "play.circle" } else { "pause.circle" },
                if next {
                    "Resumed telemetry export"
                } else {
                    "Paused telemetry export"
                },
            )?;
            after_command(app, &st, &island)
        });
    }
    {
        let (st, island) = (state.clone(), island.clone());
        tool.command("retireLegacy", move |app| {
            let mut st = st.borrow_mut();
            let changed = st.retire_legacy(app);
            notify_safe(
                app,
                "trash",
                if changed {
                    "Retired legacy telemetry LaunchAgent"
                } else {
                    "No legacy telemetry LaunchAgent found"
                },
            )?;
            after_command(app, &st, &island)
        });
    }

    {
        let st = state.clone();
        tool.on_start(move |app| on_start(app, &mut st.borrow_mut()));
    }
    tool.on_preferences_changed(move |app, values| {
        on_preferences_changed(app, &mut state.borrow_mut(), values)
    });
}

fn main() {
    let mut tool = Tool::new(VERSION);
    let state = Rc::new(RefCell::new(TelemetryState::new()));
    register(&mut tool, state.clone());
    let code = tool.serve();
    // Ensure the background worker shuts down cleanly before exit.
    if let Some(mut worker) = state.borrow_mut().worker.take() {
        worker.stop_and_join();
    }
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Cursor, Write};

    #[derive(Clone, Default)]
    struct Written(Rc<RefCell<Vec<u8>>>);

    impl Write for Written {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn written_lines(written: &Written) -> Vec<Value> {
        String::from_utf8(written.0.borrow().clone())
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn endpoint_validation() {
        assert!(is_valid_endpoint("https://otel.lab.ipv1337.dev"));
        assert!(is_valid_endpoint("http://127.0.0.1:4318"));
        assert!(!is_valid_endpoint(""));
        assert!(!is_valid_endpoint("ftp://otel.example.com"));
        assert!(!is_valid_endpoint("https://"));
        assert!(!is_valid_endpoint("https://otel.dev/foo bar"));
    }

    #[test]
    fn compact_number_formatting() {
        assert_eq!(format_compact(0), "0");
        assert_eq!(format_compact(999), "999");
        assert_eq!(format_compact(1_500), "1.5K");
        assert_eq!(format_compact(1_250_000), "1.2M");
        assert_eq!(format_compact(2_500_000_000), "2.5B");
    }

    #[test]
    fn dry_run_follows_data_folder() {
        let mut st = TelemetryState::new();
        if std::env::var("VITRUVIAN_TELEMETRY_LIVE").ok().as_deref() != Some("1") {
            st.set_dry_run_for("/tmp/conformance");
            assert!(st.dry_run);
        }
        st.set_dry_run_for(
            "/Users/x/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.telemetry",
        );
        assert!(!st.dry_run);
    }

    #[test]
    fn commands_and_panel_round_trip_in_dry_run() {
        let sent = [
            r#"{"jsonrpc":"2.0","id":"hello","method":"initialize","params":{"protocolVersions":["1","2"],"language":"en","dataFolder":"/tmp/test-telemetry"}}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":{"value":"https://otel.example.test/"}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"value":true}}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":{"value":true}}"#,
            r#"{"jsonrpc":"2.0","id":"open","method":"ui/open","params":{"panel":"telemetry"}}"#,
            r#"{"jsonrpc":"2.0","id":"cmd","method":"command/run","params":{"command":"exportNow"}}"#,
            r#"{"jsonrpc":"2.0","id":4,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":"toggle","method":"command/run","params":{"command":"toggleEnabled"}}"#,
            r#"{"jsonrpc":"2.0","id":5,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":6,"result":{}}"#,
            r#"{"jsonrpc":"2.0","method":"shutdown"}"#,
        ]
        .join("\n")
            + "\n";

        let written = Written::default();
        let state = Rc::new(RefCell::new(TelemetryState::new()));
        let mut tool = Tool::with_link(VERSION, Cursor::new(sent.into_bytes()), written.clone());
        register(&mut tool, state.clone());
        assert_eq!(tool.serve(), 0);

        let lines = written_lines(&written);
        let open = lines.iter().find(|l| l["id"] == "open").unwrap();
        assert!(open["result"]["tree"]["blocks"].is_array());
        let cmd = lines.iter().find(|l| l["id"] == "cmd").unwrap();
        assert!(cmd.get("error").is_none(), "{cmd}");
        let toggle = lines.iter().find(|l| l["id"] == "toggle").unwrap();
        assert!(toggle.get("error").is_none(), "{toggle}");

        assert_eq!(state.borrow().endpoint, "https://otel.example.test");
        assert!(!state.borrow().enabled);
        assert_eq!(state.borrow().dry_exports, 2);
    }
}
