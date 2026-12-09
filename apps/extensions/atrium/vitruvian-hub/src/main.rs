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

//! Vitruvian Hub extension (`dev.vitruvian.hub`).
//!
//! Supervises DashHub (MIT, alexistb2904/DashHub) on macOS for Vitruvian
//! Atrium so users can build touch dashboards and cast them to Google Nest Hub
//! and Cast displays over the local network.

mod http_local;
mod runtime;
mod sha256;
mod supervisor;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Map, Value};
use vitruvian_tool_kit::{
    button, choice, divider, features, heading, row, section, status, text, tree, App, Panel,
    PanelAnswer, PanelEvent, StatusOptions, Tool, ToolError, UiBlock, UiChoiceOption, UiTree,
};

use crate::supervisor::{
    is_valid_ipv4, sanitize_lan_access, HubPhase, HubPreferences, HubSnapshot, PairedScreen,
    RemotePhone, ScreenPairRequest, Supervisor, SupervisorCmd,
};

const VERSION: &str = "0.1.0";
const DEFAULT_SENTRY_DSN: &str =
    "https://828935861c1450efdb3b653f342d6bcf@sentry-ingest.ipv1337.dev/20";

fn resolve_sentry_dsn(env_dsn: Option<&str>) -> Option<String> {
    match env_dsn {
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(raw.trim().to_string()),
        None => Some(DEFAULT_SENTRY_DSN.to_string()),
    }
}

fn init_sentry(dsn: Option<&str>) -> Option<sentry::ClientInitGuard> {
    let raw = dsn?;
    if raw.parse::<sentry::types::Dsn>().is_err() {
        return None;
    }
    let guard = sentry::init((
        raw,
        sentry::ClientOptions {
            release: Some(VERSION.into()),
            ..Default::default()
        },
    ));
    Some(guard)
}

/// Ignores the app's refusal (`ToolError::App(_)`) so commands and panels stay
/// resilient under restricted `uses` or older Atrium versions.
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

fn ip_token(ip: &str) -> String {
    ip.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

fn phone_token(id: &str) -> String {
    let sanitized: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    if sanitized.is_empty() {
        "phone".to_string()
    } else {
        sanitized
    }
}

fn format_phone_show(default_phone_profile: &str) -> String {
    let trimmed = default_phone_profile.trim();
    if trimmed.is_empty() {
        String::new()
    } else if trimmed.starts_with("profile:") || trimmed.starts_with("pages:") {
        trimmed.to_string()
    } else {
        format!("profile:{trimmed}")
    }
}

#[cfg(test)]
fn is_valid_block_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('.')
        && !id.ends_with('.')
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
}

struct HubState {
    prefs: HubPreferences,
    supervisor: Option<Supervisor>,
    last_status: Option<(String, Option<String>)>,
    last_badge: Option<usize>,
    action_note: Option<String>,
}

impl HubState {
    fn new() -> Self {
        Self {
            prefs: HubPreferences::default(),
            supervisor: None,
            last_status: None,
            last_badge: None,
            action_note: None,
        }
    }

    fn ensure_supervisor(&mut self, data_folder: PathBuf) -> &Supervisor {
        if self.supervisor.is_none() {
            self.supervisor = Some(Supervisor::new(data_folder, self.prefs.clone()));
        }
        self.supervisor.as_ref().expect("supervisor initialized")
    }

    fn snapshot(&mut self, app: &App<'_>) -> HubSnapshot {
        self.ensure_supervisor(app.data_folder().to_path_buf())
            .snapshot()
    }

    fn load_preferences(&mut self, app: &mut App<'_>) {
        if let Ok(Some(Value::String(ip))) = refusal_ok(app.storage().get("defaultDisplayIp")) {
            self.prefs.default_display_ip = ip.trim().to_string();
        }
        if let Ok(Some(Value::String(profile))) =
            refusal_ok(app.storage().get("defaultPhoneProfile"))
        {
            self.prefs.default_phone_profile = profile.trim().to_string();
        }
        if let Ok(Some(Value::Bool(v))) = refusal_ok(app.storage().get("autoCast")) {
            self.prefs.auto_cast = v;
        }
        if let Ok(Some(Value::String(lan))) = refusal_ok(app.storage().get("lanAccess")) {
            self.prefs.lan_access = sanitize_lan_access(&lan).to_string();
        }
        if let Ok(Some(Value::Bool(v))) = refusal_ok(app.storage().get("allowMarketplace")) {
            self.prefs.allow_marketplace = v;
        }
        if let Ok(Some(Value::Bool(v))) = refusal_ok(app.storage().get("showIslandStatus")) {
            self.prefs.show_island_status = v;
        }
    }

    fn sync_status(&mut self, app: &mut App<'_>) -> Result<(), ToolError> {
        if !app.supports(features::STATUS) {
            return Ok(());
        }
        let snap = self.snapshot(app);
        let (state_str, activity, text_desc, icon) = if !self.prefs.show_island_status {
            (status::NONE, None, None, None)
        } else {
            match &snap.phase {
                HubPhase::DryRun => (
                    status::OK,
                    None,
                    Some("Vitruvian Hub (dry run)".into()),
                    Some("rectangle.3.group"),
                ),
                HubPhase::Provisioning(_) | HubPhase::Starting => (
                    status::BUSY,
                    Some("Setup".into()),
                    Some("Vitruvian Hub is setting up".into()),
                    Some("rectangle.3.group"),
                ),
                HubPhase::Error(err) => (
                    status::FAILURE,
                    Some("Err".into()),
                    Some(format!("Vitruvian Hub error: {err}").into()),
                    Some("exclamationmark.triangle"),
                ),
                HubPhase::Ready => {
                    let active = snap.active_cast_count();
                    if active > 0 {
                        (
                            status::OK,
                            Some(format!("{active}")),
                            Some(format!("Casting to {active} display(s)").into()),
                            Some("tv.and.hifispeaker.fill"),
                        )
                    } else {
                        (
                            status::OK,
                            None,
                            Some("Vitruvian Hub ready".into()),
                            Some("rectangle.3.group"),
                        )
                    }
                }
            }
        };

        // A badge on Hub's page while a screen waits to be allowed to answer Claude.
        let waiting = snap.pair_requests.len();
        if self.last_badge != Some(waiting) {
            let count = (waiting > 0).then_some(waiting as i64);
            let _ = refusal_ok(app.ui().badge(count, false));
            self.last_badge = Some(waiting);
        }

        let key = (state_str.to_string(), activity.clone());
        if self.last_status.as_ref() == Some(&key) {
            return Ok(());
        }
        let options = StatusOptions {
            text: text_desc,
            icon: icon.map(str::to_string),
            activity: activity.map(Into::into),
            since: None,
        };
        let _ = refusal_ok(app.ui().status_with(state_str, options))?;
        self.last_status = Some(key);
        Ok(())
    }

    fn pick_default_target(&self, snap: &HubSnapshot) -> Option<(String, String)> {
        let configured = self.prefs.default_display_ip.trim();
        if is_valid_ipv4(configured) {
            let name = snap
                .casts
                .iter()
                .find(|c| c.ip == configured)
                .map(|c| c.name.clone())
                .or_else(|| {
                    snap.discovered
                        .iter()
                        .find(|d| d.ip == configured)
                        .map(|d| d.name.clone())
                })
                .unwrap_or_default();
            return Some((configured.to_string(), name));
        }
        if let Some(c) = snap.casts.first() {
            return Some((c.ip.clone(), c.name.clone()));
        }
        if let Some(d) = snap
            .discovered
            .iter()
            .find(|d| d.touch && d.screen)
            .or_else(|| snap.discovered.iter().find(|d| d.screen))
        {
            return Some((d.ip.clone(), d.name.clone()));
        }
        None
    }

    fn island_page(&mut self, app: &App<'_>) -> UiTree {
        let snap = self.snapshot(app);
        let mut blocks: Vec<UiBlock> = Vec::new();
        blocks.push(heading("Vitruvian Hub").into());

        match &snap.phase {
            HubPhase::DryRun => {
                blocks.push(
                    row("DashHub Server")
                        .subtitle("Dry-run mode outside Application Support")
                        .icon("rectangle.3.group")
                        .trailing("Idle")
                        .into(),
                );
            }
            HubPhase::Provisioning(detail) => {
                blocks.push(
                    row("DashHub Server")
                        .subtitle(detail.as_str())
                        .icon("arrow.down.circle")
                        .trailing("Setup")
                        .into(),
                );
            }
            HubPhase::Starting => {
                blocks.push(
                    row("DashHub Server")
                        .subtitle("Starting DashHub server…")
                        .icon("bolt.circle")
                        .trailing("Starting")
                        .into(),
                );
            }
            HubPhase::Error(err) => {
                blocks.push(
                    row("DashHub Server")
                        .subtitle(err.as_str())
                        .icon("exclamationmark.triangle")
                        .trailing("Error")
                        .into(),
                );
            }
            HubPhase::Ready => {
                let subtitle = snap
                    .hub_url
                    .as_deref()
                    .unwrap_or("Listening on local network");
                let active = snap.active_cast_count();
                let trailing = if active > 0 {
                    format!("{active} live")
                } else {
                    "Ready".to_string()
                };
                blocks.push(
                    row("DashHub Server")
                        .subtitle(subtitle)
                        .icon("rectangle.3.group")
                        .trailing(trailing)
                        .into(),
                );
            }
        }

        let note = snap.last_notice.as_deref().or(self.action_note.as_deref());
        if let Some(notice) = note {
            blocks.push(text(notice).style("caption").into());
        }

        blocks.push(
            button("openEditor", "Open Dashboard Editor")
                .style("prominent")
                .into(),
        );
        blocks.push(
            button(
                "discoverDisplays",
                if snap.discovering {
                    "Scanning for Cast Displays…"
                } else {
                    "Discover Cast Displays"
                },
            )
            .into(),
        );

        if matches!(snap.phase, HubPhase::Error(_)) {
            blocks.push(button("retryServer", "Retry Setup").into());
        }

        if !snap.casts.is_empty() || !snap.discovered.is_empty() {
            blocks.push(divider().into());
        }

        for cast in &snap.casts {
            let tok = ip_token(&cast.ip);
            let btn_id = if cast.phase == "showing" {
                format!("stop_{tok}")
            } else {
                format!("cast_{tok}")
            };
            let btn_title = if cast.phase == "showing" {
                format!("Stop {}", cast.name)
            } else {
                format!("Cast to {}", cast.name)
            };
            let state_label = if let Some(err) = &cast.error {
                format!("Error: {err}")
            } else if cast.phase == "showing" && cast.page {
                "Showing dashboard".to_string()
            } else {
                cast.phase.clone()
            };
            blocks.push(
                row(cast.name.as_str())
                    .subtitle(format!("{} • {}", cast.ip, state_label))
                    .icon(if cast.phase == "showing" {
                        "tv.and.hifispeaker.fill"
                    } else {
                        "tv"
                    })
                    .trailing(if cast.phase == "showing" {
                        "Live"
                    } else {
                        "Idle"
                    })
                    .into(),
            );
            blocks.push(button(btn_id, btn_title).into());
        }

        for dev in snap.discovered.iter().filter(|d| d.screen) {
            if snap.casts.iter().any(|c| c.ip == dev.ip) {
                continue;
            }
            let tok = ip_token(&dev.ip);
            let kind = if dev.touch {
                "Touch display"
            } else {
                "Cast screen"
            };
            blocks.push(
                row(dev.name.as_str())
                    .subtitle(format!("{} • {} ({})", dev.ip, dev.model, kind))
                    .icon(if dev.touch { "display" } else { "tv" })
                    .trailing("Ready")
                    .into(),
            );
            blocks.push(button(format!("cast_{tok}"), format!("Cast to {}", dev.name)).into());
        }

        if !snap.casts.is_empty() {
            blocks.push(divider().into());
            blocks.push(button("recastAll", "Recast All Displays").into());
            blocks.push(button("stopCasting", "Stop All Casting").into());
        }

        if !snap.pair_requests.is_empty() || !snap.paired_screens.is_empty() {
            blocks.push(divider().into());
            if app.supports(features::SECTIONS) {
                blocks.push(section("Screens That Answer Claude").into());
            } else {
                blocks.push(heading("Screens That Answer Claude").into());
            }
            for req in &snap.pair_requests {
                let tok = phone_token(&req.id);
                let name = screen_name(&req.screen);
                blocks.push(
                    row(name)
                        .subtitle(format!(
                            "Wants to answer Claude. Allow only if it shows {}",
                            spaced_code(&req.code)
                        ))
                        .icon("lock.display")
                        .trailing(spaced_code(&req.code))
                        .into(),
                );
                blocks.push(button(format!("pair_allow_{tok}"), format!("Allow {name}")).into());
                blocks.push(button(format!("pair_deny_{tok}"), format!("Refuse {name}")).into());
            }
            for paired in &snap.paired_screens {
                let tok = phone_token(&paired.id);
                let name = screen_name(&paired.screen);
                blocks.push(
                    row(name)
                        .subtitle("Can answer Claude")
                        .icon("checkmark.shield")
                        .into(),
                );
                blocks.push(button(format!("pair_forget_{tok}"), format!("Forget {name}")).into());
            }
        }

        if !snap.remote_phones.is_empty() {
            blocks.push(divider().into());
            if app.supports(features::SECTIONS) {
                blocks.push(section("Connected Phones").into());
            } else {
                blocks.push(heading("Connected Phones").into());
            }
            for phone in &snap.remote_phones {
                let tok = phone_token(&phone.id);
                let title = phone.display_name();
                let state_text = if phone.hub_active {
                    "Showing dashboard"
                } else {
                    "Vitruvian Remote"
                };
                let subtitle = if !phone.model.is_empty() && phone.model != title {
                    format!("{} • {}", phone.model, state_text)
                } else {
                    state_text.to_string()
                };
                let trailing = if phone.hub_active { "Live" } else { "Ready" };
                blocks.push(
                    row(title)
                        .subtitle(subtitle)
                        .icon("iphone")
                        .trailing(trailing)
                        .into(),
                );
                let (btn_id, btn_title) = if phone.hub_active {
                    (format!("stop_phone_{tok}"), format!("Stop {title}"))
                } else {
                    (format!("cast_phone_{tok}"), format!("Cast to {title}"))
                };
                blocks.push(button(btn_id, btn_title).into());
            }
        }

        UiTree {
            blocks,
            scroll_to_bottom: None,
            header: None,
            footer: None,
        }
    }

    fn settings_page(&mut self, app: &App<'_>) -> UiTree {
        let snap = self.snapshot(app);
        let has_sections = app.supports(features::SECTIONS);
        let has_choice = app.supports(features::CHOICE);

        let lan_picker: UiBlock = if has_choice {
            choice(
                "lanAccess",
                self.prefs.lan_access.as_str(),
                vec![
                    UiChoiceOption {
                        value: "none".to_string(),
                        title: "Configured displays only".into(),
                    },
                    UiChoiceOption {
                        value: "view".to_string(),
                        title: "LAN view-only".into(),
                    },
                    UiChoiceOption {
                        value: "control".to_string(),
                        title: "LAN full control".into(),
                    },
                ],
            )
            .title("Local Network Access")
            .into()
        } else {
            vitruvian_tool_kit::field("lanAccess")
                .title("Local Network Access (none, view, control)")
                .value(self.prefs.lan_access.as_str())
                .into()
        };

        let phone_profile_picker: UiBlock = if has_choice {
            let mut opts = vec![UiChoiceOption {
                value: String::new(),
                title: "All pages (default)".into(),
            }];
            for profile in &snap.profiles {
                opts.push(UiChoiceOption {
                    value: profile.id.clone(),
                    title: profile.name.as_str().into(),
                });
            }
            let current = self.prefs.default_phone_profile.as_str();
            if !current.is_empty() && !opts.iter().any(|o| o.value == current) {
                opts.push(UiChoiceOption {
                    value: current.to_string(),
                    title: current.into(),
                });
            }
            choice("defaultPhoneProfile", current, opts)
                .title("Default Phone Cast Profile")
                .into()
        } else {
            vitruvian_tool_kit::field("defaultPhoneProfile")
                .title("Default Phone Cast Profile ID")
                .value(self.prefs.default_phone_profile.as_str())
                .into()
        };

        let status_summary = match &snap.phase {
            HubPhase::DryRun => "Dry-run mode".to_string(),
            HubPhase::Provisioning(detail) => detail.clone(),
            HubPhase::Starting => "Starting DashHub server…".to_string(),
            HubPhase::Ready => snap
                .hub_url
                .clone()
                .unwrap_or_else(|| "Running".to_string()),
            HubPhase::Error(err) => format!("Error: {err}"),
        };

        if !has_sections {
            return tree![
                row("DashHub Server")
                    .subtitle(status_summary)
                    .icon("rectangle.3.group")
                    .trailing("Status"),
                lan_picker,
                phone_profile_picker,
                button("openEditor", "Open Dashboard Editor"),
                button("discoverDisplays", "Discover Cast Displays"),
                button("repairRuntime", "Repair Python Runtime"),
                button("restartServer", "Restart DashHub Server"),
                text("Powered by DashHub (MIT). Marketplace and agent hook auto-install stay disabled by default for safety.")
                    .style("caption"),
            ];
        }

        tree![
            section("DashHub Server"),
            row("DashHub Server")
                .subtitle(status_summary)
                .icon("rectangle.3.group")
                .trailing("Status"),
            button("openEditor", "Open Dashboard Editor").style("prominent"),
            button("discoverDisplays", "Discover Cast Displays"),
            section("Network & Safety"),
            lan_picker,
            phone_profile_picker,
            text("Marketplace plugins run unsandboxed in-process; agent auto-hooks are disabled by default to avoid racing Vitruvian Remote.")
                .style("caption"),
            section("Maintenance"),
            button("repairRuntime", "Repair Python Runtime"),
            button("restartServer", "Restart DashHub Server"),
            button("openLog", "Open Server Log"),
        ]
    }
}

type Hub = Rc<RefCell<HubState>>;

fn open_editor_command(
    app: &mut App<'_>,
    hub: &mut HubState,
    record_panel_note: bool,
) -> Result<(), ToolError> {
    let snap = hub.snapshot(app);
    if let Some(url) = snap.editor_url() {
        let opened = refusal_ok(app.open().url(&url))?.unwrap_or(false);
        if opened {
            if record_panel_note {
                hub.action_note = Some("Opened dashboard editor in browser.".to_string());
            }
        } else {
            if record_panel_note {
                hub.action_note = Some("Could not open Vitruvian Hub editor URL.".to_string());
            }
            notify_safe(
                app,
                "exclamationmark.triangle",
                "Could not open Vitruvian Hub editor URL",
            )?;
        }
    } else {
        let msg = match &snap.phase {
            HubPhase::DryRun => "Vitruvian Hub is in dry-run mode",
            HubPhase::Provisioning(detail) => detail.as_str(),
            HubPhase::Starting => "Vitruvian Hub server is still starting…",
            HubPhase::Error(err) => err.as_str(),
            HubPhase::Ready => "Vitruvian Hub port unavailable",
        };
        if record_panel_note {
            hub.action_note = Some(msg.to_string());
        }
        notify_safe(app, "rectangle.3.group", msg)?;
    }
    Ok(())
}

fn find_ip_for_token(snap: &HubSnapshot, tok: &str) -> Option<(String, String)> {
    if let Some(c) = snap.casts.iter().find(|c| ip_token(&c.ip) == tok) {
        return Some((c.ip.clone(), c.name.clone()));
    }
    if let Some(d) = snap.discovered.iter().find(|d| ip_token(&d.ip) == tok) {
        return Some((d.ip.clone(), d.name.clone()));
    }
    None
}

/// "482917" as "482 917", the way the screen shows it.
fn spaced_code(code: &str) -> String {
    if code.len() == 6 && code.is_ascii() {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_string()
    }
}

fn screen_name(name: &str) -> &str {
    if name.trim().is_empty() {
        "A screen"
    } else {
        name
    }
}

fn find_pair_request<'a>(snap: &'a HubSnapshot, tok: &str) -> Option<&'a ScreenPairRequest> {
    snap.pair_requests
        .iter()
        .find(|p| phone_token(&p.id) == tok)
}

fn find_paired_screen<'a>(snap: &'a HubSnapshot, tok: &str) -> Option<&'a PairedScreen> {
    snap.paired_screens
        .iter()
        .find(|p| phone_token(&p.id) == tok)
}

fn find_phone_for_token<'a>(snap: &'a HubSnapshot, tok: &str) -> Option<&'a RemotePhone> {
    snap.remote_phones
        .iter()
        .find(|p| phone_token(&p.id) == tok)
}

fn handle_common_action(
    app: &mut App<'_>,
    hub: &mut HubState,
    block_id: &str,
) -> Result<bool, ToolError> {
    let snap = hub.snapshot(app);
    match block_id {
        "openEditor" => {
            open_editor_command(app, hub, true)?;
            return Ok(true);
        }
        "discoverDisplays" => {
            if let Some(sup) = &hub.supervisor {
                sup.send(SupervisorCmd::Discover);
            }
            notify_safe(
                app,
                "dot.radiowaves.left.and.right",
                "Scanning local network for Cast displays…",
            )?;
            return Ok(true);
        }
        "recastAll" => {
            if let Some(sup) = &hub.supervisor {
                sup.send(SupervisorCmd::RecastAll);
            }
            notify_safe(app, "arrow.clockwise", "Recasting dashboards")?;
            return Ok(true);
        }
        "stopCasting" => {
            if let Some(sup) = &hub.supervisor {
                sup.send(SupervisorCmd::UncastAll);
            }
            notify_safe(app, "stop.circle", "Stopped casting")?;
            return Ok(true);
        }
        "retryServer" | "restartServer" => {
            if let Some(sup) = &hub.supervisor {
                sup.send(SupervisorCmd::RestartServer);
            }
            notify_safe(app, "bolt.circle", "Restarting Vitruvian Hub server…")?;
            return Ok(true);
        }
        "repairRuntime" => {
            if let Some(sup) = &hub.supervisor {
                sup.send(SupervisorCmd::RepairRuntime);
            }
            notify_safe(
                app,
                "wrench.and.screwdriver",
                "Rebuilding Python 3.12 runtime…",
            )?;
            return Ok(true);
        }
        "openLog" => {
            let log_url = format!("file://{}", snap.log_path.display());
            let _ = refusal_ok(app.open().url(&log_url))?;
            return Ok(true);
        }
        other => {
            for (prefix, allow) in [("pair_allow_", true), ("pair_deny_", false)] {
                if let Some(tok) = other.strip_prefix(prefix) {
                    if let Some(req) = find_pair_request(&snap, tok) {
                        let name = screen_name(&req.screen).to_string();
                        if let Some(sup) = &hub.supervisor {
                            sup.send(SupervisorCmd::AnswerPair {
                                id: req.id.clone(),
                                screen: name.clone(),
                                allow,
                            });
                        }
                        let (icon, msg) = if allow {
                            ("checkmark.shield", format!("Letting {name} answer Claude…"))
                        } else {
                            ("xmark.shield", format!("Refusing {name}…"))
                        };
                        notify_safe(app, icon, &msg)?;
                        return Ok(true);
                    }
                }
            }
            if let Some(tok) = other.strip_prefix("pair_forget_") {
                if let Some(paired) = find_paired_screen(&snap, tok) {
                    let name = screen_name(&paired.screen).to_string();
                    if let Some(sup) = &hub.supervisor {
                        sup.send(SupervisorCmd::ForgetScreen {
                            id: paired.id.clone(),
                            screen: name.clone(),
                        });
                    }
                    notify_safe(
                        app,
                        "xmark.shield",
                        &format!("{name} can no longer answer Claude"),
                    )?;
                    return Ok(true);
                }
            }
            if let Some(tok) = other.strip_prefix("cast_phone_") {
                if let Some(phone) = find_phone_for_token(&snap, tok) {
                    let show = format_phone_show(&hub.prefs.default_phone_profile);
                    let display_name = phone.display_name().to_string();
                    if let Some(sup) = &hub.supervisor {
                        sup.send(SupervisorCmd::CastPhone {
                            device_id: phone.id.clone(),
                            name: display_name.clone(),
                            show,
                        });
                    }
                    notify_safe(
                        app,
                        "iphone",
                        &format!("Casting dashboard to {display_name}…"),
                    )?;
                    return Ok(true);
                }
            }
            if let Some(tok) = other.strip_prefix("stop_phone_") {
                if let Some(phone) = find_phone_for_token(&snap, tok) {
                    let display_name = phone.display_name().to_string();
                    if let Some(sup) = &hub.supervisor {
                        sup.send(SupervisorCmd::StopPhone {
                            device_id: phone.id.clone(),
                            name: display_name.clone(),
                        });
                    }
                    notify_safe(
                        app,
                        "stop.circle",
                        &format!("Stopping dashboard on {display_name}"),
                    )?;
                    return Ok(true);
                }
            }
            if let Some(tok) = other.strip_prefix("cast_") {
                if let Some((ip, name)) = find_ip_for_token(&snap, tok) {
                    if let Some(sup) = &hub.supervisor {
                        sup.send(SupervisorCmd::Cast {
                            ip: ip.clone(),
                            name,
                        });
                    }
                    notify_safe(
                        app,
                        "tv.and.hifispeaker.fill",
                        &format!("Casting dashboard to {ip}…"),
                    )?;
                    return Ok(true);
                }
            }
            if let Some(tok) = other.strip_prefix("stop_") {
                if let Some((ip, _)) = find_ip_for_token(&snap, tok) {
                    if let Some(sup) = &hub.supervisor {
                        sup.send(SupervisorCmd::Uncast { ip: ip.clone() });
                    }
                    notify_safe(app, "stop.circle", &format!("Stopping cast on {ip}"))?;
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn island_event(
    app: &mut App<'_>,
    hub: &mut HubState,
    event: &PanelEvent,
) -> Result<PanelAnswer, ToolError> {
    let Some(block) = event.block.as_deref() else {
        return Ok(PanelAnswer::Keep);
    };
    if handle_common_action(app, hub, block)? {
        hub.sync_status(app)?;
        return Ok(PanelAnswer::Page(hub.island_page(app)));
    }
    Ok(PanelAnswer::Keep)
}

fn settings_event(
    app: &mut App<'_>,
    hub: &mut HubState,
    event: &PanelEvent,
) -> Result<PanelAnswer, ToolError> {
    if let (Some("lanAccess"), Some(val)) = (event.block.as_deref(), event.text()) {
        let lan = sanitize_lan_access(val).to_string();
        hub.prefs.lan_access = lan.clone();
        refusal_ok(app.storage().set("lanAccess", lan.as_str()))?;
        if let Some(sup) = &hub.supervisor {
            sup.update_prefs_local(hub.prefs.clone());
        }
        return Ok(PanelAnswer::Page(hub.settings_page(app)));
    }
    if let (Some("defaultPhoneProfile"), Some(val)) = (event.block.as_deref(), event.text()) {
        let profile = val.trim().to_string();
        hub.prefs.default_phone_profile = profile.clone();
        refusal_ok(app.storage().set("defaultPhoneProfile", profile.as_str()))?;
        if let Some(sup) = &hub.supervisor {
            sup.update_prefs_local(hub.prefs.clone());
        }
        return Ok(PanelAnswer::Page(hub.settings_page(app)));
    }
    if let Some(block) = event.block.as_deref() {
        if handle_common_action(app, hub, block)? {
            hub.sync_status(app)?;
            return Ok(PanelAnswer::Page(hub.settings_page(app)));
        }
    }
    Ok(PanelAnswer::Keep)
}

fn on_start(app: &mut App<'_>, hub: &mut HubState) {
    hub.load_preferences(app);
    let data_dir = app.data_folder().to_path_buf();
    hub.ensure_supervisor(data_dir);
    let _ = hub.sync_status(app);
}

fn on_preferences_changed(app: &mut App<'_>, hub: &mut HubState, values: &Map<String, Value>) {
    if let Some(Value::String(ip)) = values.get("defaultDisplayIp") {
        hub.prefs.default_display_ip = ip.trim().to_string();
    }
    if let Some(Value::String(profile)) = values.get("defaultPhoneProfile") {
        hub.prefs.default_phone_profile = profile.trim().to_string();
    }
    if let Some(Value::Bool(v)) = values.get("autoCast") {
        hub.prefs.auto_cast = *v;
    }
    if let Some(Value::String(lan)) = values.get("lanAccess") {
        hub.prefs.lan_access = sanitize_lan_access(lan).to_string();
    }
    if let Some(Value::Bool(v)) = values.get("allowMarketplace") {
        hub.prefs.allow_marketplace = *v;
    }
    if let Some(Value::Bool(v)) = values.get("showIslandStatus") {
        hub.prefs.show_island_status = *v;
    }
    if let Some(sup) = &hub.supervisor {
        sup.update_prefs_local(hub.prefs.clone());
    }
    let _ = hub.sync_status(app);
}

fn after_command(app: &mut App<'_>, hub: &mut HubState, island: &Panel) -> Result<(), ToolError> {
    hub.sync_status(app)?;
    let page = hub.island_page(app);
    island.render(app, &page);
    Ok(())
}

fn register(tool: &mut Tool, hub: Hub) {
    let island = {
        let (open_hub, event_hub) = (hub.clone(), hub.clone());
        tool.panel(
            "hub",
            move |app, _panel| {
                let mut h = open_hub.borrow_mut();
                h.sync_status(app)?;
                Ok(Some(h.island_page(app)))
            },
            move |app, _panel, event| island_event(app, &mut event_hub.borrow_mut(), &event),
        )
    };

    {
        let (open_hub, event_hub) = (hub.clone(), hub.clone());
        tool.panel(
            "settings",
            move |app, _panel| Ok(Some(open_hub.borrow_mut().settings_page(app))),
            move |app, _panel, event| settings_event(app, &mut event_hub.borrow_mut(), &event),
        );
    }

    {
        let (hub, island) = (hub.clone(), island.clone());
        tool.command("openEditor", move |app| {
            let mut h = hub.borrow_mut();
            open_editor_command(app, &mut h, false)?;
            after_command(app, &mut h, &island)
        });
    }

    {
        let (hub, island) = (hub.clone(), island.clone());
        tool.command("castDefault", move |app| {
            let mut h = hub.borrow_mut();
            let snap = h.snapshot(app);
            if let Some((ip, name)) = h.pick_default_target(&snap) {
                if let Some(sup) = &h.supervisor {
                    sup.send(SupervisorCmd::Cast {
                        ip: ip.clone(),
                        name,
                    });
                }
                notify_safe(
                    app,
                    "tv.and.hifispeaker.fill",
                    &format!("Casting dashboard to {ip}…"),
                )?;
            } else {
                if let Some(sup) = &h.supervisor {
                    sup.send(SupervisorCmd::Discover);
                }
                notify_safe(
                    app,
                    "dot.radiowaves.left.and.right",
                    "No default Cast display set — scanning network…",
                )?;
            }
            after_command(app, &mut h, &island)
        });
    }

    {
        let (hub, island) = (hub.clone(), island.clone());
        tool.command("recastAll", move |app| {
            let mut h = hub.borrow_mut();
            let _ = h.snapshot(app);
            if let Some(sup) = &h.supervisor {
                sup.send(SupervisorCmd::RecastAll);
            }
            notify_safe(app, "arrow.clockwise", "Recasting all displays")?;
            after_command(app, &mut h, &island)
        });
    }

    {
        let (hub, island) = (hub.clone(), island.clone());
        tool.command("stopCasting", move |app| {
            let mut h = hub.borrow_mut();
            let _ = h.snapshot(app);
            if let Some(sup) = &h.supervisor {
                sup.send(SupervisorCmd::UncastAll);
            }
            notify_safe(app, "stop.circle", "Stopped casting")?;
            after_command(app, &mut h, &island)
        });
    }

    {
        let (hub, island) = (hub.clone(), island.clone());
        tool.command("discoverDisplays", move |app| {
            let mut h = hub.borrow_mut();
            let _ = h.snapshot(app);
            if let Some(sup) = &h.supervisor {
                sup.send(SupervisorCmd::Discover);
            }
            notify_safe(
                app,
                "dot.radiowaves.left.and.right",
                "Scanning local network for Cast displays…",
            )?;
            after_command(app, &mut h, &island)
        });
    }

    {
        let hub = hub.clone();
        tool.on_start(move |app| on_start(app, &mut hub.borrow_mut()));
    }
    tool.on_preferences_changed(move |app, values| {
        on_preferences_changed(app, &mut hub.borrow_mut(), values)
    });
}

fn main() {
    let _sentry_guard =
        init_sentry(resolve_sentry_dsn(std::env::var("SENTRY_DSN").ok().as_deref()).as_deref());
    let code = {
        let mut tool = Tool::new(VERSION);
        register(&mut tool, Rc::new(RefCell::new(HubState::new())));
        tool.serve()
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_codes_read_like_the_screen_shows_them() {
        assert_eq!(spaced_code("482917"), "482 917");
        assert_eq!(spaced_code("48291"), "48291");
        assert_eq!(screen_name(""), "A screen");
        assert_eq!(screen_name("Lake Office display"), "Lake Office display");
        // A paired Cast display's id has ':' and '.', which a block id can't.
        assert_eq!(phone_token("cast:192.168.1.20"), "cast_192_168_1_20");
    }

    #[test]
    fn block_id_helpers_produce_valid_ids() {
        let tok = ip_token("192.168.86.30");
        assert_eq!(tok, "192_168_86_30");
        for id in [
            "serverStatus".to_string(),
            "openEditor".to_string(),
            "discoverDisplays".to_string(),
            "retryServer".to_string(),
            "recastAll".to_string(),
            "stopCasting".to_string(),
            format!("castRow_{tok}"),
            format!("cast_{tok}"),
            format!("stop_{tok}"),
            format!("discRow_{tok}"),
        ] {
            assert!(is_valid_block_id(&id), "invalid block id: {id}");
        }
        assert!(!is_valid_block_id("cast:192.168.86.30"));
        assert!(!is_valid_block_id(".bad"));
        assert!(!is_valid_block_id("bad..id"));

        let phone_tok = phone_token("legacy:Pixel 9");
        assert_eq!(phone_tok, "legacy_Pixel_9");
        for id in [
            format!("cast_phone_{phone_tok}"),
            format!("stop_phone_{phone_tok}"),
            "defaultPhoneProfile".to_string(),
        ] {
            assert!(is_valid_block_id(&id), "invalid phone block id: {id}");
        }
        assert_eq!(format_phone_show(""), "");
        assert_eq!(format_phone_show("work"), "profile:work");
        assert_eq!(format_phone_show("profile:work"), "profile:work");
        assert_eq!(format_phone_show("pages:p1,p2"), "pages:p1,p2");
    }

    #[test]
    fn sentry_dsn_handles_empty_and_default() {
        assert_eq!(
            resolve_sentry_dsn(None),
            Some(DEFAULT_SENTRY_DSN.to_string())
        );
        assert_eq!(resolve_sentry_dsn(Some("")), None);
        assert_eq!(resolve_sentry_dsn(Some("   ")), None);
        assert_eq!(
            resolve_sentry_dsn(Some("https://a@b.dev/1")),
            Some("https://a@b.dev/1".to_string())
        );
    }
}
