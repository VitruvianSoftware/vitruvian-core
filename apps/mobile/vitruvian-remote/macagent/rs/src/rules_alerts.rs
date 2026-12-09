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

//! Low-phone-battery Mac alerts (`/v1/alerts/battery`) and per-app auto-rules
//! (`/v1/rules`) with atomic `0600` config persistence and clean state/restore tracking.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};
use vitruvian_remote_macagent_metrics::{parse_volume_settings, Timestamp};

use crate::comms::{MediaPauseOps, PhoneNotification, RealMediaPauseOps};
use crate::continuity::ContinuityState;
use crate::exec::{audio_apply, AudioRequest};
use crate::http_util::{log_act, log_line, HttpRequest, HttpResponse};
use crate::pair::{create_dir_0700, write_file_0600};
use crate::phone::PhoneBattery;

pub const BATTERY_ALERT_MIN_PERCENT: i32 = 5;
pub const BATTERY_ALERT_MAX_PERCENT: i32 = 50;
pub const BATTERY_ALERT_DEFAULT_PERCENT: i32 = 15;
pub const BATTERY_ALERT_HYSTERESIS_PERCENT: i32 = 5;

pub const MAX_APP_RULES: usize = 64;
pub const MAX_RULE_PACKAGE_LEN: usize = 128;

// ---------------------------------------------------------------------------
// Low-Phone-Battery Mac Alerts
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryAlertConfig {
    pub enabled: bool,
    pub threshold_percent: i32,
}

impl Default for BatteryAlertConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_percent: BATTERY_ALERT_DEFAULT_PERCENT,
        }
    }
}

impl BatteryAlertConfig {
    pub fn clamp_threshold(pct: i32) -> i32 {
        pct.clamp(BATTERY_ALERT_MIN_PERCENT, BATTERY_ALERT_MAX_PERCENT)
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("enabled", JsonValue::Bool(self.enabled));
        m.push(
            "threshold_percent",
            JsonValue::Int(self.threshold_percent as i64),
        );
        m.into_value()
    }
}

#[derive(Debug, Clone, Default)]
struct BatteryAlertInner {
    config: BatteryAlertConfig,
    /// Per-device `triggered` flag for the current discharge cycle.
    triggered_by_device: HashMap<String, bool>,
    last_alerted_percent: Option<i32>,
    last_alerted_at: Option<Timestamp>,
}

pub struct BatteryAlertState {
    config_path: PathBuf,
    inner: Mutex<BatteryAlertInner>,
}

impl BatteryAlertState {
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        let dir = config_dir.into();
        let config_path = dir.join("battery-alert.json");
        let config = Self::load_config(&config_path);
        Self {
            config_path,
            inner: Mutex::new(BatteryAlertInner {
                config,
                ..BatteryAlertInner::default()
            }),
        }
    }

    fn load_config(path: &PathBuf) -> BatteryAlertConfig {
        let Ok(raw) = fs::read_to_string(path) else {
            return BatteryAlertConfig::default();
        };
        let Ok(val) = JsonValue::parse(&raw) else {
            return BatteryAlertConfig::default();
        };
        let Some(obj) = val.as_object() else {
            return BatteryAlertConfig::default();
        };
        let enabled = obj.get_opt_bool("enabled").unwrap_or(true);
        let threshold_percent = obj
            .get("threshold_percent")
            .and_then(|v| v.as_i32())
            .map(BatteryAlertConfig::clamp_threshold)
            .unwrap_or(BATTERY_ALERT_DEFAULT_PERCENT);
        BatteryAlertConfig {
            enabled,
            threshold_percent,
        }
    }

    fn save_config(&self, cfg: &BatteryAlertConfig) -> Result<(), String> {
        if let Some(parent) = self.config_path.parent() {
            create_dir_0700(parent)?;
        }
        let mut text = cfg.to_json_value().to_json_string();
        text.push('\n');
        write_file_0600(&self.config_path, text.as_bytes())
    }

    pub fn status_json(&self) -> JsonValue {
        let g = self.inner.lock().unwrap();
        let triggered = g.triggered_by_device.values().any(|&t| t);
        let mut m = JsonObject::new();
        m.push("enabled", JsonValue::Bool(g.config.enabled));
        m.push(
            "threshold_percent",
            JsonValue::Int(g.config.threshold_percent as i64),
        );
        m.push("triggered", JsonValue::Bool(triggered));
        match g.last_alerted_percent {
            Some(p) => m.push("last_alerted_percent", JsonValue::Int(p as i64)),
            None => m.push("last_alerted_percent", JsonValue::Null),
        }
        match &g.last_alerted_at {
            Some(ts) => m.push("last_alerted_at", JsonValue::Str(ts.to_rfc3339())),
            None => m.push("last_alerted_at", JsonValue::Null),
        }
        m.into_value()
    }

    /// Evaluates incoming phone battery telemetry, emitting at most one `battery.low` SSE event
    /// and macOS notification per discharge cycle (`>= 5%` hysteresis or charging reset).
    /// Returns `true` if a new alert was fired.
    pub fn evaluate_battery(
        &self,
        device_id: &str,
        device_name: &str,
        battery: &PhoneBattery,
        continuity: &ContinuityState,
    ) -> bool {
        let dev_key = if device_id.trim().is_empty() {
            "default".to_string()
        } else {
            device_id.trim().to_string()
        };

        let alert_to_fire: Option<(i32, Timestamp)> = {
            let mut g = self.inner.lock().unwrap();
            if !g.config.enabled {
                g.triggered_by_device.remove(&dev_key);
                return false;
            }
            let threshold = g.config.threshold_percent;
            if battery.charging {
                g.triggered_by_device.insert(dev_key.clone(), false);
                None
            } else {
                let already = g
                    .triggered_by_device
                    .get(&dev_key)
                    .copied()
                    .unwrap_or(false);
                if !already && battery.percent <= threshold {
                    let now = Timestamp::now();
                    g.triggered_by_device.insert(dev_key.clone(), true);
                    g.last_alerted_percent = Some(battery.percent);
                    g.last_alerted_at = Some(now);
                    Some((threshold, now))
                } else {
                    if already && battery.percent >= threshold + BATTERY_ALERT_HYSTERESIS_PERCENT {
                        g.triggered_by_device.insert(dev_key.clone(), false);
                    }
                    None
                }
            }
        };

        let Some((threshold, now)) = alert_to_fire else {
            return false;
        };

        let label = if device_name.trim().is_empty() {
            "Phone"
        } else {
            device_name.trim()
        };

        let mut ev = JsonObject::new();
        if !device_id.trim().is_empty() {
            ev.push("device_id", JsonValue::Str(device_id.trim().to_string()));
        }
        ev.push("device_name", JsonValue::Str(label.to_string()));
        ev.push("percent", JsonValue::Int(battery.percent as i64));
        ev.push("threshold_percent", JsonValue::Int(threshold as i64));
        ev.push("charging", JsonValue::Bool(false));
        if let Some(temp) = battery.temperature_c {
            ev.push("temperature_c", JsonValue::from_f64(temp));
        }
        ev.push("at", JsonValue::Str(now.to_rfc3339()));

        continuity.emit_mac_event("battery.low", &ev.into_value().to_json_string());
        continuity.notify_mac_alert(
            "Phone Battery Low",
            &format!(
                "{label} battery is at {}% (alert <= {threshold}%)",
                battery.percent
            ),
        );
        log_line(&format!(
            "battery-alert: battery.low device={label:?} percent={} threshold={threshold}",
            battery.percent
        ));
        true
    }

    /// `GET /v1/alerts/battery` (read tier)
    pub fn handle_get(&self) -> HttpResponse {
        HttpResponse::json(200, &self.status_json())
    }

    /// `POST /v1/alerts/battery` (act tier)
    pub fn handle_post(&self, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(obj) = val.as_object() else {
            return HttpResponse::json_error(400, "JSON object is required");
        };

        let enabled_opt = match obj.get("enabled") {
            None | Some(JsonValue::Null) => None,
            Some(v) => match v.as_bool() {
                Some(b) => Some(b),
                None => return HttpResponse::json_error(400, "enabled must be a boolean"),
            },
        };
        let threshold_opt = match obj.get("threshold_percent") {
            None | Some(JsonValue::Null) => None,
            Some(v) => match v.as_i32() {
                Some(n) => Some(BatteryAlertConfig::clamp_threshold(n)),
                None => {
                    return HttpResponse::json_error(
                        400,
                        "threshold_percent must be an integer (5..50)",
                    )
                }
            },
        };
        if enabled_opt.is_none() && threshold_opt.is_none() {
            return HttpResponse::json_error(400, "enabled or threshold_percent is required");
        }

        let next_cfg = {
            let mut g = self.inner.lock().unwrap();
            let mut next = g.config.clone();
            if let Some(en) = enabled_opt {
                next.enabled = en;
                if !en {
                    g.triggered_by_device.clear();
                }
            }
            if let Some(th) = threshold_opt {
                next.threshold_percent = th;
            }
            if let Err(e) = self.save_config(&next) {
                return HttpResponse::json_error(500, &format!("save battery alert config: {e}"));
            }
            g.config = next.clone();
            next
        };

        log_act(
            "battery-alert",
            &format!(
                "enabled={} threshold={}%",
                next_cfg.enabled, next_cfg.threshold_percent
            ),
        );
        HttpResponse::json(200, &self.status_json())
    }
}

// ---------------------------------------------------------------------------
// Per-App Auto-Rules
// ---------------------------------------------------------------------------

pub trait MacAudioMuteOps: Send + Sync {
    fn is_muted(&self) -> Result<bool, String>;
    fn set_muted(&self, muted: bool) -> Result<(), String>;
}

pub struct RealMacAudioMuteOps;

impl MacAudioMuteOps for RealMacAudioMuteOps {
    fn is_muted(&self) -> Result<bool, String> {
        if let Some(audio) = crate::media::read_default_audio_native() {
            return Ok(audio.muted);
        }
        let out = Command::new("/usr/bin/osascript")
            .args(["-e", "get volume settings"])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("osascript volume query failed".to_string());
        }
        let parsed = parse_volume_settings(&String::from_utf8_lossy(&out.stdout))
            .map_err(|e| e.to_string())?;
        Ok(parsed.muted)
    }

    fn set_muted(&self, muted: bool) -> Result<(), String> {
        audio_apply(&AudioRequest {
            volume_percent: None,
            muted: Some(muted),
        })
        .map(|_| ())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRule {
    pub package: String,
    pub mirror: bool,
    pub pause_mac_media: bool,
    pub mute_mac: bool,
}

impl AppRule {
    pub fn validate_package(raw: &str) -> Result<String, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("package is required".to_string());
        }
        if trimmed.chars().count() > MAX_RULE_PACKAGE_LEN {
            return Err(format!("package exceeds {MAX_RULE_PACKAGE_LEN} characters"));
        }
        if !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '$'))
        {
            return Err("package contains invalid characters".to_string());
        }
        Ok(trimmed.to_string())
    }

    pub fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v
            .as_object()
            .ok_or_else(|| "rule must be a JSON object".to_string())?;
        let package = Self::validate_package(obj.get_str("package"))?;
        let mirror = match obj.get("mirror") {
            None | Some(JsonValue::Null) => true,
            Some(b) => b
                .as_bool()
                .ok_or_else(|| "mirror must be a boolean".to_string())?,
        };
        let pause_mac_media = match obj.get("pause_mac_media") {
            None | Some(JsonValue::Null) => false,
            Some(b) => b
                .as_bool()
                .ok_or_else(|| "pause_mac_media must be a boolean".to_string())?,
        };
        let mute_mac = match obj.get("mute_mac") {
            None | Some(JsonValue::Null) => false,
            Some(b) => b
                .as_bool()
                .ok_or_else(|| "mute_mac must be a boolean".to_string())?,
        };
        Ok(Self {
            package,
            mirror,
            pause_mac_media,
            mute_mac,
        })
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("package", JsonValue::Str(self.package.clone()));
        m.push("mirror", JsonValue::Bool(self.mirror));
        m.push("pause_mac_media", JsonValue::Bool(self.pause_mac_media));
        m.push("mute_mac", JsonValue::Bool(self.mute_mac));
        m.into_value()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppRulesConfig {
    pub call_mute_mac: bool,
    pub rules: Vec<AppRule>,
}

impl AppRulesConfig {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("call_mute_mac", JsonValue::Bool(self.call_mute_mac));
        m.push(
            "rules",
            JsonValue::Array(self.rules.iter().map(AppRule::to_json_value).collect()),
        );
        m.into_value()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRuleOutcome {
    pub allow_mirror: bool,
    pub paused_players: Vec<String>,
    pub muted_mac: bool,
}

#[derive(Debug, Clone, Default)]
struct ActiveRuleHold {
    paused_players: Vec<String>,
    we_muted: bool,
}

#[derive(Debug, Default)]
struct AppRulesInner {
    config: AppRulesConfig,
    muted_by_call: bool,
    last_call_state: String,
    holds: HashMap<(String, String), ActiveRuleHold>,
}

pub struct AppRulesState {
    config_path: PathBuf,
    media_ops: Arc<dyn MediaPauseOps>,
    audio_ops: Arc<dyn MacAudioMuteOps>,
    inner: Mutex<AppRulesInner>,
}

impl AppRulesState {
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        Self::with_ops(
            config_dir,
            Arc::new(RealMediaPauseOps),
            Arc::new(RealMacAudioMuteOps),
        )
    }

    pub fn with_ops(
        config_dir: impl Into<PathBuf>,
        media_ops: Arc<dyn MediaPauseOps>,
        audio_ops: Arc<dyn MacAudioMuteOps>,
    ) -> Self {
        let dir = config_dir.into();
        let config_path = dir.join("rules.json");
        let config = Self::load_config(&config_path);
        Self {
            config_path,
            media_ops,
            audio_ops,
            inner: Mutex::new(AppRulesInner {
                config,
                last_call_state: "idle".to_string(),
                ..AppRulesInner::default()
            }),
        }
    }

    fn load_config(path: &PathBuf) -> AppRulesConfig {
        let Ok(raw) = fs::read_to_string(path) else {
            return AppRulesConfig::default();
        };
        let Ok(val) = JsonValue::parse(&raw) else {
            return AppRulesConfig::default();
        };
        let Some(obj) = val.as_object() else {
            return AppRulesConfig::default();
        };
        let call_mute_mac = obj.get_opt_bool("call_mute_mac").unwrap_or(false);
        let mut rules = Vec::new();
        let mut seen = HashSet::new();
        if let Some(arr) = obj.get("rules").and_then(|v| v.as_array()) {
            for item in arr.iter().take(MAX_APP_RULES) {
                if let Ok(r) = AppRule::from_json(item) {
                    if seen.insert(r.package.clone()) {
                        rules.push(r);
                    }
                }
            }
        }
        AppRulesConfig {
            call_mute_mac,
            rules,
        }
    }

    fn save_config(&self, cfg: &AppRulesConfig) -> Result<(), String> {
        if let Some(parent) = self.config_path.parent() {
            create_dir_0700(parent)?;
        }
        let mut text = cfg.to_json_value().to_json_string();
        text.push('\n');
        write_file_0600(&self.config_path, text.as_bytes())
    }

    pub fn status_json(&self) -> JsonValue {
        let g = self.inner.lock().unwrap();
        let muted_by_rule = g.holds.values().any(|h| h.we_muted);
        let mut m = JsonObject::new();
        m.push("call_mute_mac", JsonValue::Bool(g.config.call_mute_mac));
        m.push("muted_by_call", JsonValue::Bool(g.muted_by_call));
        m.push("muted_by_rule", JsonValue::Bool(muted_by_rule));
        m.push("active_holds", JsonValue::Int(g.holds.len() as i64));
        m.push(
            "rules",
            JsonValue::Array(g.config.rules.iter().map(AppRule::to_json_value).collect()),
        );
        m.into_value()
    }

    pub fn evaluate_notification_posted(
        &self,
        notif: &PhoneNotification,
    ) -> NotificationRuleOutcome {
        let matched = {
            let g = self.inner.lock().unwrap();
            g.config
                .rules
                .iter()
                .find(|r| r.package == notif.package)
                .cloned()
        };

        let Some(rule) = matched else {
            return NotificationRuleOutcome {
                allow_mirror: true,
                paused_players: Vec::new(),
                muted_mac: false,
            };
        };

        let paused_players = if rule.pause_mac_media {
            self.media_ops.pause_playing()
        } else {
            Vec::new()
        };

        let mut we_muted = false;
        if rule.mute_mac {
            let already_muted = {
                let g = self.inner.lock().unwrap();
                g.muted_by_call || g.holds.values().any(|h| h.we_muted)
            };
            if !already_muted {
                if let Ok(false) = self.audio_ops.is_muted() {
                    if self.audio_ops.set_muted(true).is_ok() {
                        we_muted = true;
                    }
                }
            }
        }

        if !paused_players.is_empty() || we_muted {
            let mut g = self.inner.lock().unwrap();
            if g.holds.len() >= 128 {
                if let Some(first_key) = g.holds.keys().next().cloned() {
                    g.holds.remove(&first_key);
                }
            }
            g.holds.insert(
                (notif.device_id.clone(), notif.key.clone()),
                ActiveRuleHold {
                    paused_players: paused_players.clone(),
                    we_muted,
                },
            );
        }

        NotificationRuleOutcome {
            allow_mirror: rule.mirror,
            paused_players,
            muted_mac: we_muted,
        }
    }

    pub fn evaluate_notification_removed(&self, device_id: &str, key: &str) {
        let (removed, should_unmute, players_to_resume) = {
            let mut g = self.inner.lock().unwrap();
            let removed = g
                .holds
                .remove(&(device_id.to_string(), key.to_string()))
                .or_else(|| {
                    let matching = g
                        .holds
                        .keys()
                        .find(|(d, k)| k == key && (device_id.is_empty() || d.is_empty()))
                        .cloned();
                    matching.and_then(|k| g.holds.remove(&k))
                });
            let Some(hold) = removed else {
                return;
            };
            let any_mute_left = g.muted_by_call || g.holds.values().any(|h| h.we_muted);
            let should_unmute = hold.we_muted && !any_mute_left;
            let remaining_paused: HashSet<String> = g
                .holds
                .values()
                .flat_map(|h| h.paused_players.iter().cloned())
                .collect();
            let players_to_resume: Vec<String> = hold
                .paused_players
                .into_iter()
                .filter(|p| !remaining_paused.contains(p))
                .collect();
            (true, should_unmute, players_to_resume)
        };
        if !removed {
            return;
        }
        if should_unmute {
            let _ = self.audio_ops.set_muted(false);
        }
        if !players_to_resume.is_empty() {
            let _ = self.media_ops.resume_if_still_paused(&players_to_resume);
        }
    }

    pub fn on_call_state(&self, state: &str) {
        let normalized = state.trim().to_ascii_lowercase();
        let (should_mute, should_unmute) = {
            let mut g = self.inner.lock().unwrap();
            g.last_call_state = normalized.clone();
            if !g.config.call_mute_mac {
                (false, false)
            } else if matches!(normalized.as_str(), "ringing" | "offhook") {
                if g.muted_by_call {
                    (false, false)
                } else {
                    (true, false)
                }
            } else if normalized == "idle" && g.muted_by_call {
                g.muted_by_call = false;
                let any_rule_mute = g.holds.values().any(|h| h.we_muted);
                (false, !any_rule_mute)
            } else {
                (false, false)
            }
        };

        if should_mute {
            if let Ok(false) = self.audio_ops.is_muted() {
                if self.audio_ops.set_muted(true).is_ok() {
                    let mut g = self.inner.lock().unwrap();
                    if g.config.call_mute_mac
                        && matches!(g.last_call_state.as_str(), "ringing" | "offhook")
                    {
                        g.muted_by_call = true;
                    } else {
                        drop(g);
                        let _ = self.audio_ops.set_muted(false);
                    }
                }
            }
        } else if should_unmute {
            let _ = self.audio_ops.set_muted(false);
        }
    }

    /// `GET /v1/rules` (read tier)
    pub fn handle_get(&self) -> HttpResponse {
        HttpResponse::json(200, &self.status_json())
    }

    /// `POST /v1/rules` (act tier)
    pub fn handle_post(&self, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(obj) = val.as_object() else {
            return HttpResponse::json_error(400, "JSON object is required");
        };

        let call_mute_opt = match obj.get("call_mute_mac") {
            None | Some(JsonValue::Null) => None,
            Some(v) => match v.as_bool() {
                Some(b) => Some(b),
                None => return HttpResponse::json_error(400, "call_mute_mac must be a boolean"),
            },
        };

        let replace_rules: Option<Vec<AppRule>> = match obj.get("rules") {
            None | Some(JsonValue::Null) => None,
            Some(v) => {
                let Some(arr) = v.as_array() else {
                    return HttpResponse::json_error(400, "rules must be a JSON array");
                };
                if arr.len() > MAX_APP_RULES {
                    return HttpResponse::json_error(
                        400,
                        &format!("too many rules (max {MAX_APP_RULES})"),
                    );
                }
                let mut parsed = Vec::with_capacity(arr.len());
                let mut seen = HashSet::new();
                for item in arr {
                    let rule = match AppRule::from_json(item) {
                        Ok(r) => r,
                        Err(e) => return HttpResponse::json_error(400, &e),
                    };
                    if !seen.insert(rule.package.clone()) {
                        return HttpResponse::json_error(
                            400,
                            &format!("duplicate rule for package {:?}", rule.package),
                        );
                    }
                    parsed.push(rule);
                }
                Some(parsed)
            }
        };

        let upsert_rule: Option<AppRule> = if let Some(rule_val) = obj.get("rule") {
            if rule_val.is_null() {
                None
            } else {
                match AppRule::from_json(rule_val) {
                    Ok(r) => Some(r),
                    Err(e) => return HttpResponse::json_error(400, &e),
                }
            }
        } else if obj.contains_key("package") {
            match AppRule::from_json(&val) {
                Ok(r) => Some(r),
                Err(e) => return HttpResponse::json_error(400, &e),
            }
        } else {
            None
        };

        let delete_pkg: Option<String> = match obj.get("delete_package") {
            None | Some(JsonValue::Null) => None,
            Some(v) => {
                let Some(s) = v.as_str() else {
                    return HttpResponse::json_error(400, "delete_package must be a string");
                };
                match AppRule::validate_package(s) {
                    Ok(p) => Some(p),
                    Err(e) => return HttpResponse::json_error(400, &e),
                }
            }
        };

        if call_mute_opt.is_none()
            && replace_rules.is_none()
            && upsert_rule.is_none()
            && delete_pkg.is_none()
        {
            return HttpResponse::json_error(
                400,
                "rules, rule, delete_package, or call_mute_mac is required",
            );
        }

        let mut unmute_after_disable = false;
        let rules_count = {
            let mut g = self.inner.lock().unwrap();
            let mut next = g.config.clone();
            if let Some(cm) = call_mute_opt {
                next.call_mute_mac = cm;
                if !cm && g.muted_by_call {
                    g.muted_by_call = false;
                    unmute_after_disable = !g.holds.values().any(|h| h.we_muted);
                }
            }
            if let Some(new_rules) = replace_rules {
                next.rules = new_rules;
            }
            if let Some(rule) = upsert_rule {
                if let Some(existing) = next.rules.iter_mut().find(|r| r.package == rule.package) {
                    *existing = rule;
                } else {
                    if next.rules.len() >= MAX_APP_RULES {
                        return HttpResponse::json_error(
                            400,
                            &format!("too many rules (max {MAX_APP_RULES})"),
                        );
                    }
                    next.rules.push(rule);
                }
            }
            if let Some(del) = delete_pkg {
                next.rules.retain(|r| r.package != del);
            }
            if let Err(e) = self.save_config(&next) {
                return HttpResponse::json_error(500, &format!("save rules config: {e}"));
            }
            let count = next.rules.len();
            g.config = next;
            count
        };

        if unmute_after_disable {
            let _ = self.audio_ops.set_muted(false);
        }

        log_act("rules", &format!("updated count={rules_count}"));
        HttpResponse::json(200, &self.status_json())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continuity::MacOps;
    use crate::pair::Store;
    use crate::sampler::Sampler;
    use crate::server::Server;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[derive(Default)]
    struct MockMacOps {
        alerts: Mutex<Vec<(String, String)>>,
    }

    impl MacOps for MockMacOps {
        fn open_url(&self, _url: &str) -> Result<(), String> {
            Ok(())
        }
        fn notify_ping(&self, title: &str, message: &str) {
            self.alerts
                .lock()
                .unwrap()
                .push((title.to_string(), message.to_string()));
        }
        fn notify_alert(&self, title: &str, message: &str) {
            self.alerts
                .lock()
                .unwrap()
                .push((title.to_string(), message.to_string()));
        }
        fn play_chime_once(&self) {}
        fn clipboard_set(&self, _text: &str) -> Result<(), String> {
            Ok(())
        }
    }

    struct MockMediaPauseOps {
        playing: Mutex<Vec<String>>,
        paused: Mutex<Vec<String>>,
        resumed: Mutex<Vec<String>>,
    }

    impl MockMediaPauseOps {
        fn new(playing: &[&str]) -> Self {
            Self {
                playing: Mutex::new(playing.iter().map(|s| s.to_string()).collect()),
                paused: Mutex::new(Vec::new()),
                resumed: Mutex::new(Vec::new()),
            }
        }
    }

    impl MediaPauseOps for MockMediaPauseOps {
        fn pause_playing(&self) -> Vec<String> {
            let active = self.playing.lock().unwrap().clone();
            self.paused.lock().unwrap().extend(active.clone());
            self.playing.lock().unwrap().clear();
            active
        }

        fn resume_if_still_paused(&self, players: &[String]) -> Vec<String> {
            self.resumed.lock().unwrap().extend(players.to_vec());
            self.playing.lock().unwrap().extend(players.to_vec());
            players.to_vec()
        }
    }

    struct MockAudioMuteOps {
        muted: Mutex<bool>,
        changes: Mutex<Vec<bool>>,
    }

    impl MockAudioMuteOps {
        fn new(initial_muted: bool) -> Self {
            Self {
                muted: Mutex::new(initial_muted),
                changes: Mutex::new(Vec::new()),
            }
        }
    }

    impl MacAudioMuteOps for MockAudioMuteOps {
        fn is_muted(&self) -> Result<bool, String> {
            Ok(*self.muted.lock().unwrap())
        }

        fn set_muted(&self, muted: bool) -> Result<(), String> {
            *self.muted.lock().unwrap() = muted;
            self.changes.lock().unwrap().push(muted);
            Ok(())
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!(
            "macagent-rules-alerts-{}-{}-{}-{}",
            name,
            std::process::id(),
            nanos,
            seq
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn test_battery_alert_persistence_clamping_and_hysteresis() {
        let dir = temp_dir("battery");
        let store = Arc::new(Store::new(dir.clone()));
        let tok = store.ensure_token().unwrap();
        let sampler = Sampler::new(Duration::from_secs(60), "", "", Vec::new(), None);
        let mac_ops = Arc::new(MockMacOps::default());
        let continuity = Arc::new(ContinuityState::with_test_deps(
            dir.clone(),
            mac_ops.clone(),
            None,
            Duration::from_secs(1),
        ));
        let srv = Server::new(sampler, store, "", "").with_continuity(continuity.clone());
        let rx = continuity.subscribe_mac();

        // Default is enabled=true, threshold_percent=15.
        let r_get = srv.handle(&HttpRequest::new_test("GET", "/v1/alerts/battery", ""));
        assert_eq!(r_get.status, 200);
        let g = JsonValue::parse(&r_get.body_string()).unwrap();
        assert_eq!(g.get_bool("enabled"), true);
        assert_eq!(g.get_i32("threshold_percent"), 15);

        // Auth required on POST; clamping 5..50 enforced and persisted.
        assert_eq!(
            srv.handle(&HttpRequest::new_test("POST", "/v1/alerts/battery", "{}"))
                .status,
            401
        );
        let r_set = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/alerts/battery",
                r#"{"enabled":true,"threshold_percent":99}"#,
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(r_set.status, 200);
        assert_eq!(
            JsonValue::parse(&r_set.body_string())
                .unwrap()
                .get_i32("threshold_percent"),
            50
        );

        let r_set2 = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/alerts/battery",
                r#"{"enabled":true,"threshold_percent":20}"#,
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(r_set2.status, 200);
        // Reload from disk verifies persistence.
        let reloaded = BatteryAlertState::new(dir.clone());
        assert_eq!(reloaded.status_json().get_i32("threshold_percent"), 20);

        // Drop to 18% discharging -> fires once.
        let send_bat = |pct: i32, charging: bool| {
            let body = format!(
                r#"{{"device_id":"pixel-1","events":[{{"type":"battery.changed","payload":{{"percent":{pct},"charging":{charging}}}}}]}}"#
            );
            srv.handle(
                &HttpRequest::new_test("POST", "/v1/phone/events", &body)
                    .with_header("Authorization", &format!("Bearer {tok}")),
            )
        };
        assert_eq!(send_bat(18, false).status, 200);
        assert_eq!(mac_ops.alerts.lock().unwrap().len(), 1);
        let mut saw_low = false;
        while let Ok((ev, data)) = rx.try_recv() {
            if ev == "battery.low" {
                let v = JsonValue::parse(&data).unwrap();
                assert_eq!(v.get_i32("percent"), 18);
                assert_eq!(v.get_i32("threshold_percent"), 20);
                saw_low = true;
            }
        }
        assert!(saw_low);

        // Further ticks at 17% or bouncing to 22% (< 20+5=25%) do NOT spam.
        assert_eq!(send_bat(17, false).status, 200);
        assert_eq!(send_bat(22, false).status, 200);
        assert_eq!(send_bat(19, false).status, 200);
        assert_eq!(mac_ops.alerts.lock().unwrap().len(), 1);

        // Rising >= 25% (threshold + 5 hysteresis) resets cycle, so next drop <= 20% fires again.
        assert_eq!(send_bat(25, false).status, 200);
        assert_eq!(send_bat(20, false).status, 200);
        assert_eq!(mac_ops.alerts.lock().unwrap().len(), 2);

        // Charging resets cycle too.
        assert_eq!(send_bat(21, true).status, 200);
        assert_eq!(send_bat(15, false).status, 200);
        assert_eq!(mac_ops.alerts.lock().unwrap().len(), 3);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_app_rules_validation_mirror_pause_mute_and_call_mute() {
        let dir = temp_dir("rules");
        let store = Arc::new(Store::new(dir.clone()));
        let tok = store.ensure_token().unwrap();
        let sampler = Sampler::new(Duration::from_secs(60), "", "", Vec::new(), None);
        let media_ops = Arc::new(MockMediaPauseOps::new(&["Spotify"]));
        let audio_ops = Arc::new(MockAudioMuteOps::new(false));
        let rules = Arc::new(AppRulesState::with_ops(
            dir.clone(),
            media_ops.clone(),
            audio_ops.clone(),
        ));
        let srv = Server::new(sampler, store, "", "").with_app_rules(rules.clone());

        // Validation: invalid package, > 64 rules, 401 without token.
        assert_eq!(
            srv.handle(&HttpRequest::new_test("POST", "/v1/rules", "{}"))
                .status,
            401
        );
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test(
                    "POST",
                    "/v1/rules",
                    r#"{"rule":{"package":"bad pkg/1","mirror":false}}"#,
                )
                .with_header("Authorization", &format!("Bearer {tok}")),
            )
            .status,
            400
        );

        let mut too_many = Vec::new();
        for i in 0..=MAX_APP_RULES {
            too_many.push(format!(r#"{{"package":"com.app.{i}","mirror":true}}"#));
        }
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test(
                    "POST",
                    "/v1/rules",
                    &format!(r#"{{"rules":[{}]}}"#, too_many.join(",")),
                )
                .with_header("Authorization", &format!("Bearer {tok}")),
            )
            .status,
            400
        );

        // Configure rules + call_mute_mac.
        let r_set = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/rules",
                r#"{
                    "call_mute_mac": true,
                    "rules": [
                        {"package": "com.noisy.app", "mirror": false, "pause_mac_media": false, "mute_mac": false},
                        {"package": "com.urgent.app", "mirror": true, "pause_mac_media": true, "mute_mac": true}
                    ]
                }"#,
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(r_set.status, 200);

        // Reload confirms persistence.
        let reloaded = AppRulesState::new(dir.clone());
        let rel_json = reloaded.status_json();
        assert_eq!(rel_json.get_bool("call_mute_mac"), true);
        assert_eq!(rel_json.get_array("rules").unwrap().len(), 2);

        // Suppressed package does not land in comms notifications buffer.
        let ev_sup = r#"{
            "device_id":"pixel-1",
            "events":[{
                "type":"notification.posted",
                "payload":{"key":"k-sup","app":"Noisy","package":"com.noisy.app","title":"Spam","text":"x"}
            }]
        }"#;
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test("POST", "/v1/phone/events", ev_sup)
                    .with_header("Authorization", &format!("Bearer {tok}")),
            )
            .status,
            200
        );
        assert!(srv.comms.list_buffered_notifications(None).is_empty());

        // Urgent package mirrors, pauses Spotify, and mutes Mac.
        let ev_urg = r#"{
            "device_id":"pixel-1",
            "events":[{
                "type":"notification.posted",
                "payload":{"key":"k-urg","app":"Urgent","package":"com.urgent.app","title":"Alert","text":"Call"}
            }]
        }"#;
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test("POST", "/v1/phone/events", ev_urg)
                    .with_header("Authorization", &format!("Bearer {tok}")),
            )
            .status,
            200
        );
        assert_eq!(srv.comms.list_buffered_notifications(None).len(), 1);
        assert_eq!(
            *media_ops.paused.lock().unwrap(),
            vec!["Spotify".to_string()]
        );
        assert_eq!(*audio_ops.muted.lock().unwrap(), true);

        // Removing urgent notification restores Spotify & unmutes Mac.
        let ev_rm = r#"{
            "device_id":"pixel-1",
            "events":[{"type":"notification.removed","payload":{"key":"k-urg"}}]
        }"#;
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test("POST", "/v1/phone/events", ev_rm)
                    .with_header("Authorization", &format!("Bearer {tok}")),
            )
            .status,
            200
        );
        assert_eq!(
            *media_ops.resumed.lock().unwrap(),
            vec!["Spotify".to_string()]
        );
        assert_eq!(*audio_ops.muted.lock().unwrap(), false);

        // Telephony call_mute_mac mutes on ringing and unmutes on idle.
        let ev_call = r#"{
            "device_id":"pixel-1",
            "events":[{"type":"telephony.state","payload":{"state":"ringing","number":"123","name":"Alice"}}]
        }"#;
        srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/events", ev_call)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(*audio_ops.muted.lock().unwrap(), true);

        let ev_idle = r#"{
            "device_id":"pixel-1",
            "events":[{"type":"telephony.state","payload":{"state":"idle"}}]
        }"#;
        srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/events", ev_idle)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(*audio_ops.muted.lock().unwrap(), false);

        // Upsert & delete_package work cleanly.
        let r_del = srv.handle(
            &HttpRequest::new_test("POST", "/v1/rules", r#"{"delete_package":"com.noisy.app"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(r_del.status, 200);
        assert_eq!(
            JsonValue::parse(&r_del.body_string())
                .unwrap()
                .get_array("rules")
                .unwrap()
                .len(),
            1
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
