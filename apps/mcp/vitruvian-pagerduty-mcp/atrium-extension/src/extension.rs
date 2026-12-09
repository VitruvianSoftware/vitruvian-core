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

//! What the extension shows and does, apart from the app: the closed
//! island's status, the island page of incidents, the settings page, and
//! what each button and command does. Nothing here talks to the app, so a
//! test drives all of it with a recorded `pdctl` (see `pd_bridge::testing`).
//!
//! The kit's loop wakes only when the app sends something, so the extension
//! refreshes when it starts, when a panel opens, and after each tap or
//! command. `pdctl snapshot` reads the cache the watcher keeps, so that is
//! cheap, and its poll interval is the watcher's, which Settings shows.

use vitruvian_tool_kit::{
    button, divider, heading, row, spacer, status, text, StatusOptions, UiBlock, UiTree,
};

use crate::pd_bridge::{
    Action, BridgeError, Doctor, Incident, IncidentStatus, PdBridge, PdRunner, Snapshot,
};

/// What to type to set PagerDuty up.
pub const SETUP_COMMAND: &str = "pdctl setup --token";
/// What to do when `pdctl` is not there.
pub const INSTALL_HINT: &str =
    "Install pdctl and put it on your PATH (or set PDCTL_BIN to its path).";
/// The most incidents the island page lists.
const MAX_SHOWN: usize = 5;
/// The most on-call lines the island page lists.
const MAX_ONCALL: usize = 4;

/// How the extension stands with PagerDuty.
#[derive(Clone, Debug, PartialEq)]
pub enum Health {
    /// Nothing has been asked yet.
    Unknown,
    Ready,
    /// There is no `pdctl`.
    NotInstalled,
    /// `pdctl` is there, and has no token or login yet.
    NotConfigured,
    /// Something else is wrong, in a few words.
    Error(String),
}

/// What the app can draw, as far as the page cares.
#[derive(Clone, Copy, Debug, Default)]
pub struct Caps {
    /// Rows may carry a badge (`ui.richRows`).
    pub rich_rows: bool,
}

/// What goes on the closed island.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusView {
    /// One of the kit's `status` words.
    pub state: &'static str,
    /// Six characters or fewer; empty for none.
    pub activity: String,
    /// What it means, for VoiceOver and the tooltip.
    pub text: String,
}

impl StatusView {
    pub fn options(&self) -> StatusOptions {
        StatusOptions {
            text: Some(self.text.clone().into()),
            activity: (!self.activity.is_empty()).then(|| self.activity.clone().into()),
            ..StatusOptions::default()
        }
    }
}

/// What a tap did, for the notice and the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    /// A line to show on the page; None when there is nothing to say.
    pub notice: Option<String>,
    /// The tap did not do what it asked.
    pub failed: bool,
}

/// A tap on one of the island page's buttons.
#[derive(Clone, Debug, PartialEq)]
pub enum Tap {
    Refresh,
    Dashboard,
    Ack(String),
    Snooze(String),
    AskResolve(String),
    ConfirmResolve(String),
    CancelResolve,
}

impl Tap {
    /// The button's id: `ack.<incident>`, `refresh`, ...
    pub fn parse(block: &str) -> Option<Tap> {
        match block.split_once('.') {
            None => match block {
                "refresh" => Some(Tap::Refresh),
                "dashboard" => Some(Tap::Dashboard),
                _ => None,
            },
            Some((kind, id)) => {
                let id = id.to_string();
                match kind {
                    "ack" => Some(Tap::Ack(id)),
                    "snooze" => Some(Tap::Snooze(id)),
                    "resolve" => Some(Tap::AskResolve(id)),
                    "confirm" => Some(Tap::ConfirmResolve(id)),
                    "cancel" => Some(Tap::CancelResolve),
                    _ => None,
                }
            }
        }
    }
}

pub struct Extension<R: PdRunner> {
    bridge: PdBridge<R>,
    health: Health,
    snapshot: Snapshot,
    doctor: Option<Doctor>,
    /// The incident whose Resolve has been pressed once.
    pending_resolve: Option<String>,
    flash: Option<(String, bool)>,
}

impl<R: PdRunner> Extension<R> {
    pub fn new(runner: R) -> Extension<R> {
        Extension {
            bridge: PdBridge::new(runner),
            health: Health::Unknown,
            snapshot: Snapshot::default(),
            doctor: None,
            pending_resolve: None,
            flash: None,
        }
    }

    #[cfg(test)]
    pub fn health(&self) -> &Health {
        &self.health
    }

    /// Reads the incidents and the on-call, and works out how things stand.
    pub fn refresh(&mut self) {
        match self.bridge.snapshot() {
            Ok(snapshot) if snapshot.configured => {
                self.snapshot = snapshot;
                self.health = Health::Ready;
            }
            Ok(_) => {
                self.forget_incidents();
                self.classify_by_doctor(None);
            }
            Err(BridgeError::NotFound) => {
                self.forget_incidents();
                self.health = Health::NotInstalled;
            }
            Err(error) => {
                self.forget_incidents();
                self.classify_by_doctor(Some(error.to_string()));
            }
        }
    }

    /// Asks `pdctl doctor` how setup stands, then refreshes if it is done.
    pub fn refresh_doctor(&mut self) {
        match self.bridge.doctor() {
            Ok(doctor) if doctor.configured => {
                self.doctor = Some(doctor);
                self.refresh();
            }
            Ok(doctor) => {
                self.doctor = Some(doctor);
                self.forget_incidents();
                self.health = Health::NotConfigured;
            }
            Err(BridgeError::NotFound) => {
                self.forget_incidents();
                self.health = Health::NotInstalled;
            }
            Err(error) => {
                self.forget_incidents();
                self.health = Health::Error(error.to_string());
            }
        }
    }

    fn forget_incidents(&mut self) {
        self.snapshot.incidents.clear();
        self.snapshot.oncall.clear();
        self.pending_resolve = None;
    }

    fn classify_by_doctor(&mut self, why: Option<String>) {
        match self.bridge.doctor() {
            Ok(doctor) if !doctor.configured => {
                self.doctor = Some(doctor);
                self.health = Health::NotConfigured;
            }
            Ok(doctor) => {
                self.doctor = Some(doctor);
                self.health = Health::Error(why.unwrap_or_else(|| "PagerDuty check failed".into()));
            }
            Err(BridgeError::NotFound) => self.health = Health::NotInstalled,
            Err(error) => self.health = Health::Error(why.unwrap_or_else(|| error.to_string())),
        }
    }

    // The closed island.

    pub fn status(&self) -> StatusView {
        let view = |state, activity: &str, words: &str| StatusView {
            state,
            activity: activity.to_string(),
            text: words.to_string(),
        };
        match &self.health {
            Health::Unknown => view(status::NONE, "", "PagerDuty is loading"),
            Health::NotInstalled => view(status::NONE, "", "pdctl is not installed"),
            Health::NotConfigured => view(status::NONE, "", "PagerDuty is not set up"),
            Health::Error(why) => StatusView {
                state: status::FAILURE,
                activity: "Err".into(),
                text: format!("PagerDuty: {why}"),
            },
            Health::Ready => {
                let triggered = self.snapshot.triggered();
                let acked = self.snapshot.acknowledged();
                let words = format!("{triggered} triggered, {acked} acknowledged");
                if triggered > 0 {
                    let p1 = self
                        .snapshot
                        .incidents
                        .iter()
                        .filter(|i| i.status == IncidentStatus::Triggered && i.is_p1())
                        .count();
                    let activity = if p1 > 0 {
                        format!("{} P1", p1.min(99))
                    } else {
                        format!("{} New", triggered.min(99))
                    };
                    view(status::ATTENTION, &activity, &words)
                } else if acked > 0 {
                    view(status::BUSY, &format!("{} Ack", acked.min(99)), &words)
                } else if self.snapshot.me_on_call() {
                    view(
                        status::OK,
                        "On-call",
                        "No active incidents. You are on call",
                    )
                } else {
                    view(status::OK, "", "No active incidents")
                }
            }
        }
    }

    /// The count for the island page's badge in the Explore gallery.
    pub fn badge_count(&self) -> Option<i64> {
        match self.health {
            Health::Ready => {
                let n = self.snapshot.incidents.len() as i64;
                (n > 0).then_some(n)
            }
            _ => None,
        }
    }

    // The island page.

    /// Triggered first, P1 first among them, then acknowledged; each group in
    /// the order `pdctl` sent.
    fn ordered(&self) -> Vec<&Incident> {
        let mut list: Vec<&Incident> = self.snapshot.incidents.iter().collect();
        list.sort_by_key(|i| {
            let group = if i.status == IncidentStatus::Triggered {
                0
            } else {
                1
            };
            (group, if i.is_p1() { 0 } else { 1 })
        });
        list
    }

    pub fn page(&self, caps: Caps) -> UiTree {
        let mut blocks: Vec<UiBlock> = vec![heading("PagerDuty")];
        if let Some((words, failed)) = &self.flash {
            let line = text(words.clone());
            blocks.push(
                if *failed {
                    line.style("caption")
                } else {
                    line.style("secondary")
                }
                .into(),
            );
        }
        match &self.health {
            Health::Unknown => blocks.push(text("Loading...").into()),
            Health::NotInstalled => {
                blocks.push(text("pdctl was not found.").into());
                blocks.push(text(INSTALL_HINT).style("secondary").into());
            }
            Health::NotConfigured => {
                blocks.push(text("PagerDuty is not set up yet.").into());
                blocks.push(text(SETUP_COMMAND).style("monospaced").into());
            }
            Health::Error(why) => {
                blocks.push(text(format!("Could not read PagerDuty: {why}")).into());
            }
            Health::Ready => self.ready_blocks(caps, &mut blocks),
        }
        blocks.push(spacer(None));
        blocks.push(button("refresh", "Refresh").into());
        blocks.push(button("dashboard", "Open dashboard").into());
        UiTree {
            blocks,
            scroll_to_bottom: None,
            header: None,
            footer: None,
        }
    }

    fn ready_blocks(&self, caps: Caps, blocks: &mut Vec<UiBlock>) {
        let incidents = self.ordered();
        if incidents.is_empty() {
            blocks.push(text("No active incidents.").into());
        } else {
            blocks.push(
                text(format!(
                    "{} triggered, {} acknowledged",
                    self.snapshot.triggered(),
                    self.snapshot.acknowledged()
                ))
                .style("secondary")
                .into(),
            );
        }
        for incident in incidents.iter().take(MAX_SHOWN) {
            blocks.push(divider());
            self.incident_blocks(incident, caps, blocks);
        }
        if incidents.len() > MAX_SHOWN {
            blocks.push(
                text(format!(
                    "+{} more in the dashboard",
                    incidents.len() - MAX_SHOWN
                ))
                .style("caption")
                .into(),
            );
        }
        blocks.push(divider());
        blocks.push(heading("On call"));
        if self.snapshot.oncall.is_empty() {
            blocks.push(text("No on-call information.").style("secondary").into());
        }
        for duty in self.snapshot.oncall.iter().take(MAX_ONCALL) {
            let mut parts: Vec<String> = Vec::new();
            parts.extend(duty.schedule.clone().or_else(|| duty.policy.clone()));
            if let Some(level) = duty.level {
                parts.push(format!("L{level}"));
            }
            if let Some(until) = &duty.until {
                parts.push(format!("until {}", short_time(until)));
            }
            let mut line = row(duty.user.clone()).icon("person.fill");
            if !parts.is_empty() {
                line = line.subtitle(parts.join(" \u{b7} "));
            }
            if duty.is_me {
                line = line.trailing("You");
            }
            blocks.push(line.into());
        }
    }

    fn incident_blocks(&self, incident: &Incident, caps: Caps, blocks: &mut Vec<UiBlock>) {
        let mut parts: Vec<String> = Vec::new();
        parts.extend(incident.priority.clone());
        parts.extend(incident.number.as_ref().map(|n| format!("#{n}")));
        parts.extend(incident.service.clone());
        parts.push(incident.status.label());
        if let Some(runbook) = &incident.runbook {
            parts.push(match &runbook.autonomy {
                Some(autonomy) => format!("Runbook: {} ({autonomy})", runbook.name),
                None => format!("Runbook: {}", runbook.name),
            });
        }
        let icon = match incident.status {
            IncidentStatus::Triggered => "exclamationmark.triangle.fill",
            _ => "checkmark.circle",
        };
        let mut line = row(incident.title.clone())
            .icon(icon)
            .subtitle(parts.join(" \u{b7} "))
            .emphasis(incident.status == IncidentStatus::Triggered);
        if let Some(created) = &incident.created_at {
            line = line.trailing(short_time(created));
        }
        if caps.rich_rows && incident.runbook.is_some() {
            line = line.badge("Runbook");
        }
        blocks.push(line.into());
        if self.pending_resolve.as_deref() == Some(incident.id.as_str()) {
            blocks.push(
                button(format!("confirm.{}", incident.id), "Confirm resolve")
                    .style("destructive")
                    .into(),
            );
            blocks.push(button(format!("cancel.{}", incident.id), "Cancel").into());
            return;
        }
        if incident.status == IncidentStatus::Triggered {
            blocks.push(
                button(format!("ack.{}", incident.id), "Ack")
                    .style("prominent")
                    .into(),
            );
        }
        blocks.push(button(format!("snooze.{}", incident.id), "Snooze 1h").into());
        blocks.push(button(format!("resolve.{}", incident.id), "Resolve").into());
    }

    // The settings page.

    pub fn settings_page(&self) -> UiTree {
        let region = self
            .doctor
            .as_ref()
            .and_then(|d| d.region.clone())
            .or_else(|| self.snapshot.region.clone());
        let poll = self
            .doctor
            .as_ref()
            .and_then(|d| d.poll_interval_secs)
            .or(self.snapshot.poll_interval_secs);
        let (setup_icon, setup_words) = match &self.health {
            Health::Unknown => ("ellipsis.circle", "Not checked yet".to_string()),
            Health::Ready => {
                let how = self.doctor.as_ref().and_then(|d| d.auth.clone());
                let who = self.doctor.as_ref().and_then(|d| d.user.clone());
                let words = match (how, who) {
                    (Some(how), Some(who)) => format!("Signed in as {who} ({how})"),
                    (Some(how), None) => format!("Signed in ({how})"),
                    (None, Some(who)) => format!("Signed in as {who}"),
                    (None, None) => "Signed in".to_string(),
                };
                ("checkmark.circle.fill", words)
            }
            Health::NotInstalled => ("xmark.circle", "pdctl was not found".to_string()),
            Health::NotConfigured => ("xmark.circle", "Not set up".to_string()),
            Health::Error(why) => ("exclamationmark.triangle", why.clone()),
        };
        let mut blocks: Vec<UiBlock> = vec![
            heading("PagerDuty"),
            row("Setup").icon(setup_icon).subtitle(setup_words).into(),
            row("Region")
                .icon("globe")
                .subtitle(region.unwrap_or_else(|| "Unknown".into()))
                .into(),
            row("Poll interval")
                .icon("timer")
                .subtitle(match poll {
                    Some(seconds) => format!("{seconds} seconds"),
                    None => "Unknown".to_string(),
                })
                .into(),
        ];
        match &self.health {
            Health::NotInstalled => {
                blocks.push(text(INSTALL_HINT).style("secondary").into());
            }
            Health::NotConfigured | Health::Error(_) | Health::Unknown => {
                let command = self
                    .doctor
                    .as_ref()
                    .and_then(|d| d.setup_command.clone())
                    .unwrap_or_else(|| SETUP_COMMAND.to_string());
                if self.health != Health::Unknown {
                    blocks.push(text("To set up, run this in a terminal:").into());
                    blocks.push(text(command).style("monospaced").into());
                    blocks.push(
                        text("Then run `pdctl doctor` to check it.")
                            .style("caption")
                            .into(),
                    );
                }
            }
            Health::Ready => {}
        }
        if let Some(doctor) = &self.doctor {
            for problem in doctor.problems.iter().take(3) {
                blocks.push(text(problem.clone()).style("caption").into());
            }
        }
        blocks.push(button("recheck", "Check again").into());
        UiTree {
            blocks,
            scroll_to_bottom: None,
            header: None,
            footer: None,
        }
    }

    /// What a tap on the settings page does: check again.
    pub fn settings_tap(&mut self, block: &str) -> bool {
        if block == "recheck" {
            self.refresh_doctor();
            true
        } else {
            false
        }
    }

    // What the buttons do.

    fn known(&self, id: &str) -> Option<&Incident> {
        self.snapshot.incidents.iter().find(|i| i.id == id)
    }

    fn label_of(incident: &Incident) -> String {
        match &incident.number {
            Some(n) => format!("#{n}"),
            None => incident.id.clone(),
        }
    }

    /// Runs a tap on the island page.
    pub fn tap(&mut self, block: &str) -> Option<Done> {
        let tap = Tap::parse(block)?;
        self.flash = None;
        let done = match tap {
            Tap::Refresh => {
                self.pending_resolve = None;
                self.refresh();
                Done::default()
            }
            Tap::Dashboard => match self.bridge.dashboard() {
                Ok(true) => Done {
                    notice: Some("Opening the dashboard".into()),
                    failed: false,
                },
                Ok(false) => Done {
                    notice: Some("Reopened the running dashboard".into()),
                    failed: false,
                },
                Err(error) => Done {
                    notice: Some(error.to_string()),
                    failed: true,
                },
            },
            Tap::CancelResolve => {
                self.pending_resolve = None;
                Done::default()
            }
            Tap::Ack(id) => self.act(Action::Ack, &id),
            Tap::Snooze(id) => self.act(Action::SNOOZE_ONE_HOUR, &id),
            Tap::AskResolve(id) => match self.known(&id).map(Self::label_of) {
                Some(label) => {
                    self.pending_resolve = Some(id);
                    Done {
                        notice: Some(format!("Press Confirm resolve to resolve {label}")),
                        failed: false,
                    }
                }
                None => self.gone(),
            },
            Tap::ConfirmResolve(id) => {
                if self.pending_resolve.as_deref() == Some(id.as_str()) {
                    self.pending_resolve = None;
                    self.act(Action::Resolve, &id)
                } else {
                    self.pending_resolve = None;
                    Done {
                        notice: Some("Press Resolve first, then Confirm resolve".into()),
                        failed: true,
                    }
                }
            }
        };
        if let Some(words) = &done.notice {
            self.flash = Some((words.clone(), done.failed));
        }
        Some(done)
    }

    /// An incident the page showed has gone from the list since.
    fn gone(&mut self) -> Done {
        self.refresh();
        Done {
            notice: Some("That incident is no longer listed".into()),
            failed: true,
        }
    }

    /// Does `action` to an incident that is in the list, then reads the list
    /// again.
    fn act(&mut self, action: Action, id: &str) -> Done {
        self.pending_resolve = None;
        let Some(label) = self.known(id).map(Self::label_of) else {
            return self.gone();
        };
        match self.bridge.action(&action, id) {
            Ok(_) => {
                self.refresh();
                Done {
                    notice: Some(format!("{} {label}", action.done_word())),
                    failed: false,
                }
            }
            Err(error) => Done {
                notice: Some(format!("Could not do that to {label}: {error}")),
                failed: true,
            },
        }
    }

    /// The newest incident that `pick` accepts, by when it started.
    fn latest(&self, pick: impl Fn(&Incident) -> bool) -> Option<String> {
        let mut best: Option<&Incident> = None;
        for incident in self.snapshot.incidents.iter().filter(|i| pick(i)) {
            let newer = match best {
                None => true,
                Some(b) => incident.created_at > b.created_at,
            };
            if newer {
                best = Some(incident);
            }
        }
        best.map(|i| i.id.clone())
    }

    /// Runs a Command Bar command. The words to show, or the words that say
    /// why it was refused.
    pub fn command(&mut self, id: &str) -> Result<String, String> {
        self.flash = None;
        match id {
            "refreshIncidents" => {
                self.refresh();
                self.ready()?;
                Ok(format!(
                    "PagerDuty: {} active",
                    self.snapshot.incidents.len()
                ))
            }
            "ackLatestIncident" => {
                self.refresh();
                self.ready()?;
                let Some(target) = self.latest(|i| i.status == IncidentStatus::Triggered) else {
                    return Err("No triggered incident to acknowledge".into());
                };
                self.command_action(Action::Ack, &target)
            }
            "snoozeLatestIncident" => {
                self.refresh();
                self.ready()?;
                let Some(target) = self.latest(|i| i.status.is_active()) else {
                    return Err("No active incident to snooze".into());
                };
                self.command_action(Action::SNOOZE_ONE_HOUR, &target)
            }
            "openDashboard" => match self.bridge.dashboard() {
                Ok(true) => Ok("Opening the PagerDuty dashboard".into()),
                Ok(false) => Ok("Reopened the PagerDuty dashboard (already running)".into()),
                Err(error) => Err(error.to_string()),
            },
            _ => Err("No such command".into()),
        }
    }

    fn command_action(&mut self, action: Action, id: &str) -> Result<String, String> {
        let done = self.act(action, id);
        if let Some(words) = &done.notice {
            self.flash = Some((words.clone(), done.failed));
        }
        match (done.failed, done.notice) {
            (false, Some(words)) => Ok(words),
            (_, words) => Err(words.unwrap_or_else(|| "That did not work".into())),
        }
    }

    /// Ok when PagerDuty can be read; otherwise why not.
    fn ready(&self) -> Result<(), String> {
        match &self.health {
            Health::Ready => Ok(()),
            Health::NotInstalled => Err("pdctl was not found".into()),
            Health::NotConfigured => Err(format!("PagerDuty is not set up: run {SETUP_COMMAND}")),
            Health::Error(why) => Err(why.clone()),
            Health::Unknown => Err("PagerDuty has not been read yet".into()),
        }
    }
}

/// `2026-12-08T20:46:29Z` as `20:46 UTC`; anything else as it is, cut short.
pub fn short_time(stamp: &str) -> String {
    let bytes = stamp.as_bytes();
    if stamp.is_ascii() && bytes.len() >= 16 && bytes[10] == b'T' && bytes[13] == b':' {
        let clock = &stamp[11..16];
        if stamp.ends_with('Z') || stamp.ends_with("+00:00") {
            return format!("{clock} UTC");
        }
        return clock.to_string();
    }
    stamp.chars().take(16).collect()
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use vitruvian_tool_kit::UiBlockContent;
    use vitruvian_tool_kit::UiText;

    use super::*;
    use crate::pd_bridge::testing::MockRunner;

    const SNAPSHOT: &str = r#"{
      "configured": true, "region": "us", "poll_seconds": 30,
      "incidents": [
        {"id":"QA","incident_number":1,"title":"Old page","priority":"P3","status":"triggered",
         "service":{"name":"web"},"created_at":"2026-12-08T10:00:00Z"},
        {"id":"QB","incident_number":2,"title":"DB down","priority":"P1","status":"triggered",
         "service":{"name":"db"},"created_at":"2026-12-08T11:00:00Z",
         "matched_runbook":{"id":"db","title":"db-failover","autonomy":"auto"}},
        {"id":"QC","incident_number":3,"title":"Slow","status":"acknowledged",
         "service":"api","created_at":"2026-12-08T12:00:00Z"}
      ],
      "oncalls": [{"user_name":"Ada","schedule_name":"Primary","level":1,
                   "end":"2026-12-09T08:00:00Z","is_me":true}]
    }"#;

    const EMPTY: &str = r#"{"configured":true,"incidents":[],"oncalls":[]}"#;
    const UNCONFIGURED_DOCTOR: &str =
        r#"{"ok":false,"configured":false,"authenticated":false,"auth_mode":null}"#;

    fn ext() -> (Extension<Rc<MockRunner>>, Rc<MockRunner>) {
        let mock = Rc::new(MockRunner::default());
        (Extension::new(mock.clone()), mock)
    }

    fn loaded(snapshot: &str) -> (Extension<Rc<MockRunner>>, Rc<MockRunner>) {
        let (mut e, mock) = ext();
        mock.answer(snapshot);
        e.refresh();
        mock.calls.borrow_mut().clear();
        (e, mock)
    }

    fn plain(text: &UiText) -> String {
        match text {
            UiText::Plain(s) => s.clone(),
            UiText::Languages(m) => m.get("en").cloned().unwrap_or_default(),
        }
    }

    /// Every word on a page, one per line.
    fn words(tree: &UiTree) -> String {
        let mut out = Vec::new();
        for block in &tree.blocks {
            match &block.content {
                UiBlockContent::Text(t) => out.push(plain(&t.text)),
                UiBlockContent::Heading(h) => out.push(plain(&h.text)),
                UiBlockContent::Button(b) => out.push(format!("[{}]", plain(&b.title))),
                UiBlockContent::Row(r) => {
                    out.push(plain(&r.title));
                    if let Some(s) = &r.subtitle {
                        out.push(plain(s));
                    }
                }
                _ => {}
            }
        }
        out.join("\n")
    }

    fn ids(tree: &UiTree) -> Vec<String> {
        tree.blocks.iter().filter_map(|b| b.id.clone()).collect()
    }

    #[test]
    fn status_counts_p1_first() {
        let (e, _) = loaded(SNAPSHOT);
        let s = e.status();
        assert_eq!(s.state, status::ATTENTION);
        assert_eq!(s.activity, "1 P1");
        assert_eq!(s.text, "2 triggered, 1 acknowledged");
        assert!(s.activity.chars().count() <= 6);
    }

    #[test]
    fn status_other_states() {
        let (e, _) = loaded(
            r#"{"incidents":[{"id":"A","title":"t","status":"triggered"},
                              {"id":"B","title":"t","status":"triggered"}]}"#,
        );
        assert_eq!(e.status().activity, "2 New");
        let (e, _) = loaded(r#"{"incidents":[{"id":"A","title":"t","status":"acknowledged"}]}"#);
        assert_eq!(
            (e.status().state, e.status().activity.as_str()),
            (status::BUSY, "1 Ack")
        );
        let (e, _) = loaded(r#"{"incidents":[],"oncalls":[{"user_name":"Ada","is_me":true}]}"#);
        assert_eq!(
            (e.status().state, e.status().activity.as_str()),
            (status::OK, "On-call")
        );
        let (e, _) = loaded(EMPTY);
        assert_eq!(
            (e.status().state, e.status().activity.as_str()),
            (status::OK, "")
        );
        assert_eq!(e.badge_count(), None);
    }

    #[test]
    fn page_lists_incidents_with_actions_and_runbook() {
        let (e, _) = loaded(SNAPSHOT);
        let page = e.page(Caps { rich_rows: true });
        let text = words(&page);
        // P1 triggered first, then the other triggered one, then acknowledged.
        let (db, old, slow) = (
            text.find("DB down").unwrap(),
            text.find("Old page").unwrap(),
            text.find("Slow").unwrap(),
        );
        assert!(db < old && old < slow, "{text}");
        assert!(text.contains("Runbook: db-failover (auto)"));
        assert!(text.contains("On call") && text.contains("Ada"));
        assert!(text.contains("until 08:00 UTC"));
        let ids = ids(&page);
        for want in [
            "ack.QA",
            "ack.QB",
            "snooze.QA",
            "snooze.QB",
            "snooze.QC",
            "resolve.QB",
            "refresh",
        ] {
            assert!(ids.contains(&want.to_string()), "{want} in {ids:?}");
        }
        assert!(
            !ids.contains(&"ack.QC".to_string()),
            "an acked one has no Ack"
        );
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "ids are unique");
        assert!(page.blocks.iter().any(|b| matches!(&b.content,
            UiBlockContent::Row(r) if r.badge.is_some())));
        let plain_page = e.page(Caps::default());
        assert!(!plain_page.blocks.iter().any(|b| matches!(&b.content,
            UiBlockContent::Row(r) if r.badge.is_some())));
    }

    #[test]
    fn ack_and_snooze_dispatch_then_refresh() {
        let (mut e, mock) = loaded(SNAPSHOT);
        mock.answer(r#"{"ok":true}"#);
        mock.answer(EMPTY);
        let done = e.tap("ack.QB").unwrap();
        assert_eq!(done.notice.as_deref(), Some("Acknowledged #2"));
        assert!(!done.failed);
        assert_eq!(
            mock.called(),
            vec!["action ack QB --json", "snapshot --json"]
        );
        assert!(words(&e.page(Caps::default())).contains("Acknowledged #2"));

        let (mut e, mock) = loaded(SNAPSHOT);
        mock.answer(r#"{"ok":true}"#);
        mock.answer(SNAPSHOT);
        e.tap("snooze.QC").unwrap();
        assert_eq!(
            mock.called(),
            vec!["action snooze QC --duration 1h --json", "snapshot --json"]
        );
    }

    #[test]
    fn resolve_takes_two_taps() {
        let (mut e, mock) = loaded(SNAPSHOT);
        let first = e.tap("resolve.QB").unwrap();
        assert!(!first.failed);
        assert!(mock.called().is_empty(), "the first tap runs nothing");
        let page = e.page(Caps::default());
        assert!(ids(&page).contains(&"confirm.QB".to_string()));
        assert!(ids(&page).contains(&"cancel.QB".to_string()));
        assert!(!ids(&page).contains(&"resolve.QB".to_string()));

        // Cancel puts the Resolve button back and runs nothing.
        e.tap("cancel.QB").unwrap();
        assert!(mock.called().is_empty());
        assert!(ids(&e.page(Caps::default())).contains(&"resolve.QB".to_string()));

        // A confirm that was never asked for runs nothing.
        let bare = e.tap("confirm.QB").unwrap();
        assert!(bare.failed && mock.called().is_empty());

        // Ask, then confirm: it runs, with --confirm.
        e.tap("resolve.QB").unwrap();
        mock.answer("{}");
        mock.answer(EMPTY);
        let done = e.tap("confirm.QB").unwrap();
        assert_eq!(done.notice.as_deref(), Some("Resolved #2"));
        assert_eq!(
            mock.called(),
            vec!["action resolve QB --confirm --json", "snapshot --json"]
        );
    }

    #[test]
    fn confirm_for_another_incident_is_refused() {
        let (mut e, mock) = loaded(SNAPSHOT);
        e.tap("resolve.QB").unwrap();
        let done = e.tap("confirm.QA").unwrap();
        assert!(done.failed);
        assert!(mock.called().is_empty());
        // And the pending one was cleared by it.
        let again = e.tap("confirm.QB").unwrap();
        assert!(again.failed && mock.called().is_empty());
    }

    #[test]
    fn unknown_incident_never_reaches_pdctl() {
        let (mut e, mock) = loaded(SNAPSHOT);
        mock.answer(SNAPSHOT);
        let done = e.tap("ack.ZZZ").unwrap();
        assert!(done.failed);
        assert_eq!(
            mock.called(),
            vec!["snapshot --json"],
            "only the re-read ran"
        );
        assert_eq!(e.tap("nonsense"), None);
        assert_eq!(e.tap("ack"), None);
    }

    #[test]
    fn failed_action_is_said_and_not_refreshed() {
        let (mut e, mock) = loaded(SNAPSHOT);
        mock.fail(1, "PagerDuty said no");
        let done = e.tap("ack.QB").unwrap();
        assert!(done.failed);
        assert!(done.notice.unwrap().contains("PagerDuty said no"));
        assert_eq!(mock.called(), vec!["action ack QB --json"]);
    }

    #[test]
    fn unconfigured_shows_setup() {
        let (mut e, mock) = ext();
        mock.fail(1, "not configured");
        mock.answer(UNCONFIGURED_DOCTOR);
        e.refresh();
        assert_eq!(e.health(), &Health::NotConfigured);
        assert_eq!(mock.called(), vec!["snapshot --json", "doctor --json"]);
        let s = e.status();
        assert_eq!((s.state, s.activity.as_str()), (status::NONE, ""));
        let page = words(&e.page(Caps::default()));
        assert!(page.contains(SETUP_COMMAND) && page.contains("not set up"));
        assert!(!ids(&e.page(Caps::default()))
            .iter()
            .any(|i| i.starts_with("ack.")));
        let settings = words(&e.settings_page());
        assert!(settings.contains("Not set up") && settings.contains(SETUP_COMMAND));
        mock.fail(1, "not configured");
        mock.answer(UNCONFIGURED_DOCTOR);
        assert!(e
            .command("ackLatestIncident")
            .unwrap_err()
            .contains("not set up"));
    }

    #[test]
    fn snapshot_that_says_not_configured_asks_doctor() {
        let (mut e, mock) = ext();
        mock.answer(r#"{"configured":false}"#);
        mock.answer(UNCONFIGURED_DOCTOR);
        e.refresh();
        assert_eq!(e.health(), &Health::NotConfigured);
    }

    #[test]
    fn missing_pdctl_is_said() {
        let (mut e, mock) = ext();
        mock.error(BridgeError::NotFound);
        e.refresh();
        assert_eq!(e.health(), &Health::NotInstalled);
        assert_eq!(mock.called(), vec!["snapshot --json"]);
        assert!(words(&e.page(Caps::default())).contains("pdctl was not found"));
        assert!(words(&e.settings_page()).contains("PATH"));
        assert_eq!(e.status().text, "pdctl is not installed");
        // Offline: an empty script means every call is "not found".
        assert_eq!(e.command("openDashboard").is_ok(), true);
    }

    #[test]
    fn other_failures_show_as_an_error_status() {
        let (mut e, mock) = ext();
        mock.fail(2, "network down");
        mock.answer(r#"{"ok":false,"configured":true,"authenticated":true}"#);
        e.refresh();
        assert_eq!(e.health(), &Health::Error("network down".into()));
        let s = e.status();
        assert_eq!((s.state, s.activity.as_str()), (status::FAILURE, "Err"));
        assert!(words(&e.page(Caps::default())).contains("network down"));
    }

    #[test]
    fn settings_show_region_poll_and_auth() {
        let (mut e, mock) = ext();
        mock.answer(
            r#"{"ok":true,"configured":true,"authenticated":true,"auth_mode":"token",
                "user":"Ada","region":"eu","poll_seconds":45}"#,
        );
        mock.answer(EMPTY);
        e.refresh_doctor();
        assert_eq!(mock.called(), vec!["doctor --json", "snapshot --json"]);
        let text = words(&e.settings_page());
        assert!(text.contains("Signed in as Ada (token)"), "{text}");
        assert!(text.contains("eu") && text.contains("45 seconds"), "{text}");
        assert!(!text.contains(SETUP_COMMAND));
    }

    #[test]
    fn recheck_runs_doctor() {
        let (mut e, mock) = ext();
        mock.answer(UNCONFIGURED_DOCTOR);
        assert!(e.settings_tap("recheck"));
        assert_eq!(e.health(), &Health::NotConfigured);
        assert!(!e.settings_tap("other"));
    }

    #[test]
    fn commands_dispatch() {
        // refreshIncidents
        let (mut e, mock) = loaded(SNAPSHOT);
        mock.answer(SNAPSHOT);
        assert_eq!(
            e.command("refreshIncidents").unwrap(),
            "PagerDuty: 3 active"
        );

        // ackLatestIncident: the newest triggered one, QB, not QA, not acked QC.
        let (mut e, mock) = loaded(SNAPSHOT);
        mock.answer(SNAPSHOT);
        mock.answer("{}");
        mock.answer(EMPTY);
        assert_eq!(e.command("ackLatestIncident").unwrap(), "Acknowledged #2");
        assert_eq!(
            mock.called(),
            vec!["snapshot --json", "action ack QB --json", "snapshot --json"]
        );

        // snoozeLatestIncident: the newest active one, the acked QC.
        let (mut e, mock) = loaded(SNAPSHOT);
        mock.answer(SNAPSHOT);
        mock.answer("{}");
        mock.answer(EMPTY);
        assert_eq!(e.command("snoozeLatestIncident").unwrap(), "Snoozed #3");
        assert_eq!(mock.called()[1], "action snooze QC --duration 1h --json");

        // Nothing to ack.
        let (mut e, mock) = loaded(EMPTY);
        mock.answer(EMPTY);
        assert!(e.command("ackLatestIncident").is_err());
        mock.answer(EMPTY);
        assert!(e.command("snoozeLatestIncident").is_err());

        // openDashboard runs `pdctl dashboard`, once.
        assert!(e.command("openDashboard").unwrap().contains("Opening"));
        assert!(e.command("openDashboard").unwrap().contains("already"));
        assert_eq!(e.command("bogus").unwrap_err(), "No such command");
    }

    #[test]
    fn dashboard_button_runs_dashboard() {
        let (mut e, mock) = loaded(EMPTY);
        e.tap("dashboard").unwrap();
        assert_eq!(mock.called(), vec!["dashboard"]);
    }

    #[test]
    fn short_times() {
        assert_eq!(short_time("2026-12-08T20:46:29Z"), "20:46 UTC");
        assert_eq!(short_time("2026-12-08T20:46:29-08:00"), "20:46");
        assert_eq!(
            short_time("yesterday at lunch time, ish"),
            "yesterday at lun"
        );
    }

    #[test]
    fn page_is_within_protocol_limits() {
        let many: Vec<String> = (0..30)
            .map(|n| format!(r#"{{"id":"Q{n}","title":"t{n}","status":"triggered"}}"#))
            .collect();
        let (e, _) = loaded(&format!(r#"{{"incidents":[{}]}}"#, many.join(",")));
        let page = e.page(Caps::default());
        assert!(page.blocks.len() <= 200);
        assert!(words(&page).contains("+25 more"));
    }
}
