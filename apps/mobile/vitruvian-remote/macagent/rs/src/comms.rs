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

//! Slice 2 Comms handlers (`notifications`, `telephony`, `contacts`, `sms`) and
//! the opt-in `pausemusic` auto-pause state machine.

use std::collections::VecDeque;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};

use crate::continuity::ContinuityState;
use crate::http_util::{log_act, HttpRequest, HttpResponse};
use crate::phone::{
    first_text_content, PhoneBridge, PhoneCallState, PHONE_OUTBOUND_TIMEOUT, PHONE_TOOL_TIMEOUT,
};

pub const MAX_NOTIFICATIONS: usize = 100;
pub const MAX_NOTIFICATION_TITLE_CHARS: usize = 256;
pub const MAX_NOTIFICATION_TEXT_CHARS: usize = 4096;
pub const MAX_SMS_TEXT_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq)]
pub struct PhoneNotification {
    pub key: String,
    pub app: String,
    pub package: String,
    pub title: String,
    pub text: String,
    pub when: String,
    pub can_reply: bool,
    pub ongoing: bool,
    pub device_id: String,
}

impl PhoneNotification {
    pub fn from_json(v: &JsonValue, fallback_device_id: &str) -> Option<Self> {
        let obj = v.as_object()?;
        let key: String = obj
            .get_str("key")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(256)
            .collect();
        if key.is_empty() {
            return None;
        }
        let app: String = obj
            .get_str("app")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(128)
            .collect();
        let package: String = obj
            .get_str("package")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(128)
            .collect();
        let title: String = obj
            .get_str("title")
            .trim()
            .chars()
            .take(MAX_NOTIFICATION_TITLE_CHARS)
            .collect();
        let text: String = obj
            .get_str("text")
            .trim()
            .chars()
            .take(MAX_NOTIFICATION_TEXT_CHARS)
            .collect();
        let when: String = obj
            .get_str("when")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        let dev: String = obj
            .get_str("device_id")
            .trim()
            .chars()
            .filter(|c| c.is_ascii_graphic())
            .take(128)
            .collect();
        let device_id = if dev.is_empty() {
            fallback_device_id.to_string()
        } else {
            dev
        };
        Some(Self {
            key,
            app,
            package,
            title,
            text,
            when,
            can_reply: obj.get_bool("can_reply"),
            ongoing: obj.get_bool("ongoing"),
            device_id,
        })
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("key", JsonValue::Str(self.key.clone()));
        m.push("app", JsonValue::Str(self.app.clone()));
        m.push("package", JsonValue::Str(self.package.clone()));
        m.push("title", JsonValue::Str(self.title.clone()));
        m.push("text", JsonValue::Str(self.text.clone()));
        m.push("when", JsonValue::Str(self.when.clone()));
        m.push("can_reply", JsonValue::Bool(self.can_reply));
        m.push("ongoing", JsonValue::Bool(self.ongoing));
        if !self.device_id.is_empty() {
            m.push("device_id", JsonValue::Str(self.device_id.clone()));
        }
        m.into_value()
    }
}

/// Side-effect interface for pausing and resuming active macOS media players.
pub trait MediaPauseOps: Send + Sync {
    /// Pauses any currently playing macOS media players and returns their identifiers.
    fn pause_playing(&self) -> Vec<String>;
    /// Resumes each player in `players` ONLY if it is still paused, returning resumed IDs.
    fn resume_if_still_paused(&self, players: &[String]) -> Vec<String>;
}

pub struct RealMediaPauseOps;

impl RealMediaPauseOps {
    fn run_osascript(script: &str) -> Option<String> {
        let out = Command::new("/usr/bin/osascript")
            .args(["-e", script])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }
}

impl MediaPauseOps for RealMediaPauseOps {
    fn pause_playing(&self) -> Vec<String> {
        let mut paused = Vec::new();
        for app in ["Spotify", "Music"] {
            let script = format!(
                "if application \"{app}\" is running then\n\
                 tell application \"{app}\" to if player state is playing then\n\
                 pause\n\
                 return \"{app}\"\n\
                 end if\n\
                 end if\n\
                 return \"\""
            );
            if Self::run_osascript(&script).is_some_and(|s| s == app) {
                paused.push(app.to_string());
            }
        }
        let qt_script = "if application \"QuickTime Player\" is running then\n\
            tell application \"QuickTime Player\"\n\
            set didPause to false\n\
            repeat with d in documents\n\
            if playing of d is true then\n\
            pause d\n\
            set didPause to true\n\
            end if\n\
            end repeat\n\
            if didPause then return \"QuickTime Player\"\n\
            end tell\n\
            end if\n\
            return \"\"";
        if Self::run_osascript(qt_script).is_some_and(|s| s == "QuickTime Player") {
            paused.push("QuickTime Player".to_string());
        }
        paused
    }

    fn resume_if_still_paused(&self, players: &[String]) -> Vec<String> {
        let mut resumed = Vec::new();
        for player in players {
            match player.as_str() {
                "Spotify" | "Music" => {
                    let script = format!(
                        "if application \"{player}\" is running then\n\
                         tell application \"{player}\" to if player state is paused then\n\
                         play\n\
                         return \"{player}\"\n\
                         end if\n\
                         end if\n\
                         return \"\""
                    );
                    if Self::run_osascript(&script).is_some_and(|s| s == *player) {
                        resumed.push(player.clone());
                    }
                }
                "QuickTime Player" => {
                    let script = "if application \"QuickTime Player\" is running then\n\
                        tell application \"QuickTime Player\"\n\
                        if (count of documents) > 0 and playing of document 1 is false then\n\
                        play document 1\n\
                        return \"QuickTime Player\"\n\
                        end if\n\
                        end tell\n\
                        end if\n\
                        return \"\"";
                    if Self::run_osascript(script).is_some_and(|s| s == "QuickTime Player") {
                        resumed.push(player.clone());
                    }
                }
                _ => {}
            }
        }
        resumed
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PauseMusicStatus {
    pub enabled: bool,
    pub resume_after_call: bool,
    pub paused_by_call: bool,
    pub paused_players: Vec<String>,
    pub last_call_state: String,
}

impl PauseMusicStatus {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("enabled", JsonValue::Bool(self.enabled));
        m.push("resume_after_call", JsonValue::Bool(self.resume_after_call));
        m.push("paused_by_call", JsonValue::Bool(self.paused_by_call));
        m.push(
            "paused_players",
            JsonValue::Array(
                self.paused_players
                    .iter()
                    .map(|p| JsonValue::from_str_val(p))
                    .collect(),
            ),
        );
        m.push(
            "last_call_state",
            JsonValue::Str(self.last_call_state.clone()),
        );
        m.into_value()
    }
}

#[derive(Debug)]
struct PauseMusicInner {
    enabled: bool,
    resume_after_call: bool,
    paused_by_call: bool,
    paused_players: Vec<String>,
    last_call_state: String,
}

/// Opt-in state machine that pauses active macOS media on `ringing`/`offhook`
/// and resumes on `idle` ONLY if it paused playback itself.
pub struct PauseMusicController {
    ops: Arc<dyn MediaPauseOps>,
    inner: Mutex<PauseMusicInner>,
}

impl PauseMusicController {
    pub fn new(ops: Arc<dyn MediaPauseOps>) -> Self {
        Self {
            ops,
            inner: Mutex::new(PauseMusicInner {
                enabled: false,
                resume_after_call: true,
                paused_by_call: false,
                paused_players: Vec::new(),
                last_call_state: "idle".to_string(),
            }),
        }
    }

    pub fn status(&self) -> PauseMusicStatus {
        let g = self.inner.lock().unwrap();
        PauseMusicStatus {
            enabled: g.enabled,
            resume_after_call: g.resume_after_call,
            paused_by_call: g.paused_by_call,
            paused_players: g.paused_players.clone(),
            last_call_state: g.last_call_state.clone(),
        }
    }

    pub fn set_config(&self, enabled: Option<bool>, resume_after_call: Option<bool>) {
        let mut g = self.inner.lock().unwrap();
        if let Some(en) = enabled {
            g.enabled = en;
            if !en {
                // Never leave stale paused_by_call state when the user turns the feature off.
                g.paused_by_call = false;
                g.paused_players.clear();
            }
        }
        if let Some(res) = resume_after_call {
            g.resume_after_call = res;
        }
    }

    pub fn on_call_state(&self, state: &str) {
        let normalized = state.trim().to_ascii_lowercase();
        let (enabled, should_pause, resume_players) = {
            let mut g = self.inner.lock().unwrap();
            g.last_call_state = normalized.clone();
            if !g.enabled {
                (false, false, None)
            } else if matches!(normalized.as_str(), "ringing" | "offhook") {
                if g.paused_by_call {
                    (true, false, None)
                } else {
                    (true, true, None)
                }
            } else if normalized == "idle" && g.paused_by_call {
                let players = std::mem::take(&mut g.paused_players);
                g.paused_by_call = false;
                let to_resume = if g.resume_after_call {
                    Some(players)
                } else {
                    None
                };
                (true, false, to_resume)
            } else {
                (true, false, None)
            }
        };

        if !enabled {
            return;
        }
        if should_pause {
            let paused = self.ops.pause_playing();
            if !paused.is_empty() {
                let mut g = self.inner.lock().unwrap();
                // Re-check enabled and idle in case state changed concurrently while osascript ran.
                if g.enabled && matches!(g.last_call_state.as_str(), "ringing" | "offhook") {
                    g.paused_by_call = true;
                    g.paused_players = paused;
                }
            }
        } else if let Some(players) = resume_players {
            if !players.is_empty() {
                let _ = self.ops.resume_if_still_paused(&players);
            }
        }
    }
}

pub struct CommsState {
    notifications: Mutex<VecDeque<PhoneNotification>>,
    pub pause_music: Arc<PauseMusicController>,
}

impl Default for CommsState {
    fn default() -> Self {
        Self::new()
    }
}

impl CommsState {
    pub fn new() -> Self {
        Self::with_media_ops(Arc::new(RealMediaPauseOps))
    }

    pub fn with_media_ops(ops: Arc<dyn MediaPauseOps>) -> Self {
        Self {
            notifications: Mutex::new(VecDeque::with_capacity(MAX_NOTIFICATIONS)),
            pause_music: Arc::new(PauseMusicController::new(ops)),
        }
    }

    pub fn insert_notification(&self, notif: PhoneNotification) {
        let mut g = self.notifications.lock().unwrap();
        g.retain(|existing| !(existing.key == notif.key && existing.device_id == notif.device_id));
        if g.len() >= MAX_NOTIFICATIONS {
            g.pop_back();
        }
        g.push_front(notif);
    }

    pub fn ingest_notification_posted(
        &self,
        device_id: &str,
        payload: &JsonValue,
    ) -> Option<PhoneNotification> {
        let notif = PhoneNotification::from_json(payload, device_id)?;
        self.insert_notification(notif.clone());
        Some(notif)
    }

    pub fn ingest_notification_removed(
        &self,
        device_id: &str,
        payload: &JsonValue,
    ) -> Option<String> {
        let key = payload.get_str("key").trim();
        if key.is_empty() {
            return None;
        }
        let dev = payload.get_str("device_id").trim();
        let effective_dev = if dev.is_empty() { device_id } else { dev };
        let mut g = self.notifications.lock().unwrap();
        g.retain(|n| {
            if n.key != key {
                return true;
            }
            !effective_dev.is_empty() && !n.device_id.is_empty() && n.device_id != effective_dev
        });
        Some(key.to_string())
    }

    pub fn ingest_telephony_state(
        &self,
        phone: &PhoneBridge,
        device_id: &str,
        payload: &JsonValue,
    ) -> Option<PhoneCallState> {
        let cs = PhoneCallState::from_json(payload)?;
        let dev_opt = (!device_id.is_empty()).then_some(device_id);
        phone.update_call_state(dev_opt, cs.clone());
        self.pause_music.on_call_state(&cs.state);
        Some(cs)
    }

    pub fn list_buffered_notifications(&self, device_id: Option<&str>) -> Vec<PhoneNotification> {
        let g = self.notifications.lock().unwrap();
        let dev = device_id.map(str::trim).filter(|s| !s.is_empty());
        g.iter()
            .filter(|n| {
                dev.is_none() || Some(n.device_id.as_str()) == dev || n.device_id.is_empty()
            })
            .cloned()
            .collect()
    }

    fn dispatch_phone_json(
        phone: &PhoneBridge,
        device_id: Option<&str>,
        tool: &str,
        args: JsonValue,
        timeout: Duration,
        fallback_err: &str,
    ) -> Result<JsonValue, HttpResponse> {
        match phone.call_target(device_id, tool, args, timeout) {
            Ok(res) if !res.is_error => {
                let text = first_text_content(&res);
                if text.trim().is_empty() {
                    Ok(JsonValue::empty_object())
                } else {
                    JsonValue::parse(&text)
                        .map_err(|_| HttpResponse::json_error(502, "phone returned invalid JSON"))
                }
            }
            Ok(res) => {
                let msg = first_text_content(&res);
                Err(HttpResponse::json_error(
                    502,
                    if msg.is_empty() { fallback_err } else { &msg },
                ))
            }
            Err(e) => Err(HttpResponse::json_error(503, &e)),
        }
    }

    /// `GET /v1/phone/notifications` (act tier)
    pub fn handle_notifications_list(
        &self,
        phone: &PhoneBridge,
        req: &HttpRequest,
    ) -> HttpResponse {
        let dev_param = req.query_param("device_id");
        let dev_ref = dev_param
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let refresh = req
            .query_param("refresh")
            .is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes"));

        let cached = self.list_buffered_notifications(dev_ref);
        let mut source = "buffer";
        let items = if (cached.is_empty() || refresh) && phone.connected() {
            let mut args = JsonObject::new();
            args.push("n", JsonValue::Int(50));
            match Self::dispatch_phone_json(
                phone,
                dev_ref,
                "notifications.list",
                args.into_value(),
                PHONE_TOOL_TIMEOUT,
                "could not read phone notifications",
            ) {
                Ok(parsed) => {
                    source = "live";
                    let fallback_dev = dev_ref
                        .map(str::to_string)
                        .or_else(|| phone.primary_device_id())
                        .unwrap_or_default();
                    let mut live = Vec::new();
                    if let Some(arr) = parsed.get("notifications").and_then(|v| v.as_array()) {
                        for item in arr {
                            if let Some(n) = PhoneNotification::from_json(item, &fallback_dev) {
                                live.push(n);
                            }
                        }
                    }
                    let mut g = self.notifications.lock().unwrap();
                    g.retain(|n| {
                        !fallback_dev.is_empty()
                            && !n.device_id.is_empty()
                            && n.device_id != fallback_dev
                    });
                    for n in live.iter().rev() {
                        if g.len() < MAX_NOTIFICATIONS {
                            g.push_front(n.clone());
                        }
                    }
                    live
                }
                Err(resp) if cached.is_empty() && refresh => return resp,
                Err(_) => cached,
            }
        } else {
            cached
        };

        let mut resp = JsonObject::new();
        resp.push(
            "notifications",
            JsonValue::Array(items.iter().map(PhoneNotification::to_json_value).collect()),
        );
        resp.push("count", JsonValue::Int(items.len() as i64));
        resp.push("source", JsonValue::Str(source.to_string()));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `POST /v1/phone/notifications/action` (act tier)
    pub fn handle_notifications_action(
        &self,
        phone: &PhoneBridge,
        continuity: &ContinuityState,
        req: &HttpRequest,
    ) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let key = val.get_str("key").trim().to_string();
        let action = val.get_str("action").trim().to_ascii_lowercase();
        let dev = val.get_str("device_id").trim().to_string();
        let dev_ref = (!dev.is_empty()).then_some(dev.as_str());
        if key.is_empty() {
            return HttpResponse::json_error(400, "key is required");
        }
        match action.as_str() {
            "dismiss" => {
                log_act("notif-dismiss", &key);
                let mut args = JsonObject::new();
                args.push("key", JsonValue::Str(key.clone()));
                match Self::dispatch_phone_json(
                    phone,
                    dev_ref,
                    "notifications.dismiss",
                    args.into_value(),
                    PHONE_TOOL_TIMEOUT,
                    "notification dismiss failed",
                ) {
                    Ok(_) => {
                        {
                            let mut g = self.notifications.lock().unwrap();
                            g.retain(|n| n.key != key);
                        }
                        let mut ev = JsonObject::new();
                        ev.push("key", JsonValue::Str(key.clone()));
                        continuity.emit_mac_event(
                            "notification.removed",
                            &ev.into_value().to_json_string(),
                        );
                        let mut resp = JsonObject::new();
                        resp.push("ok", JsonValue::Bool(true));
                        resp.push("action", JsonValue::Str("dismiss".to_string()));
                        resp.push("key", JsonValue::Str(key));
                        HttpResponse::json(200, &resp.into_value())
                    }
                    Err(resp) => resp,
                }
            }
            "reply" => {
                let text = val.get_str("text").to_string();
                if text.trim().is_empty() {
                    return HttpResponse::json_error(400, "text is required for action=reply");
                }
                if text.len() > MAX_NOTIFICATION_TEXT_CHARS {
                    return HttpResponse::json_error(413, "reply text exceeds 4 KiB limit");
                }
                // Redact reply content from agent logs.
                log_act("notif-reply", &key);
                let mut args = JsonObject::new();
                args.push("key", JsonValue::Str(key.clone()));
                args.push("text", JsonValue::Str(text));
                match Self::dispatch_phone_json(
                    phone,
                    dev_ref,
                    "notifications.reply",
                    args.into_value(),
                    PHONE_OUTBOUND_TIMEOUT,
                    "notification reply failed",
                ) {
                    Ok(_) => {
                        let mut resp = JsonObject::new();
                        resp.push("ok", JsonValue::Bool(true));
                        resp.push("action", JsonValue::Str("reply".to_string()));
                        resp.push("key", JsonValue::Str(key));
                        HttpResponse::json(200, &resp.into_value())
                    }
                    Err(resp) => resp,
                }
            }
            _ => HttpResponse::json_error(400, "action must be dismiss or reply"),
        }
    }

    /// `POST /v1/phone/call-action` (act tier)
    pub fn handle_call_action(
        &self,
        phone: &PhoneBridge,
        continuity: &ContinuityState,
        req: &HttpRequest,
    ) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let action = val.get_str("action").trim().to_ascii_lowercase();
        let dev = val.get_str("device_id").trim().to_string();
        let dev_ref = (!dev.is_empty()).then_some(dev.as_str());

        match action.as_str() {
            "dismiss" => {
                log_act("call-dismiss", "dismiss");
                let cs = PhoneCallState {
                    state: "idle".to_string(),
                    number: String::new(),
                    name: String::new(),
                    updated_at: Some(vitruvian_remote_macagent_metrics::Timestamp::now()),
                };
                phone.update_call_state(dev_ref, cs.clone());
                self.pause_music.on_call_state("idle");
                continuity.emit_mac_event("telephony.state", &cs.to_json_value().to_json_string());
                let mut resp = JsonObject::new();
                resp.push("ok", JsonValue::Bool(true));
                resp.push("action", JsonValue::Str("dismiss".to_string()));
                HttpResponse::json(200, &resp.into_value())
            }
            "mute_ringer" => {
                log_act("call-mute", "mute_ringer");
                let mut args = JsonObject::new();
                args.push("action", JsonValue::Str("mute_ringer".to_string()));
                match Self::dispatch_phone_json(
                    phone,
                    dev_ref,
                    "phone.telephony.action",
                    args.into_value(),
                    PHONE_TOOL_TIMEOUT,
                    "mute ringer failed",
                ) {
                    Ok(_) => {
                        let mut resp = JsonObject::new();
                        resp.push("ok", JsonValue::Bool(true));
                        resp.push("action", JsonValue::Str("mute_ringer".to_string()));
                        HttpResponse::json(200, &resp.into_value())
                    }
                    Err(resp) => resp,
                }
            }
            "decline" => {
                log_act("call-decline", "decline");
                let mut args = JsonObject::new();
                args.push("action", JsonValue::Str("decline".to_string()));
                match Self::dispatch_phone_json(
                    phone,
                    dev_ref,
                    "phone.telephony.action",
                    args.into_value(),
                    PHONE_OUTBOUND_TIMEOUT,
                    "call decline failed",
                ) {
                    Ok(_) => {
                        let mut resp = JsonObject::new();
                        resp.push("ok", JsonValue::Bool(true));
                        resp.push("action", JsonValue::Str("decline".to_string()));
                        HttpResponse::json(200, &resp.into_value())
                    }
                    Err(resp) => resp,
                }
            }
            "reply_sms" => {
                let mut number = val.get_str("number").trim().to_string();
                if number.is_empty() {
                    if let Some(cs) = phone.current_call_state() {
                        number = cs.number;
                    }
                }
                let text = val.get_str("text").to_string();
                if number.is_empty() || text.trim().is_empty() {
                    return HttpResponse::json_error(
                        400,
                        "number and text are required for action=reply_sms",
                    );
                }
                if text.len() > MAX_SMS_TEXT_BYTES {
                    return HttpResponse::json_error(413, "SMS text exceeds 4 KiB limit");
                }
                log_act("call-reply-sms", "reply_sms");
                let (tool_name, args) = if phone.has_tool(dev_ref, "phone.telephony.action") {
                    let mut a = JsonObject::new();
                    a.push("action", JsonValue::Str("reply_sms".to_string()));
                    a.push("number", JsonValue::Str(number.clone()));
                    a.push("text", JsonValue::Str(text));
                    ("phone.telephony.action", a.into_value())
                } else {
                    let mut a = JsonObject::new();
                    a.push("to", JsonValue::Str(number.clone()));
                    a.push("body", JsonValue::Str(text));
                    ("sms.send", a.into_value())
                };
                match Self::dispatch_phone_json(
                    phone,
                    dev_ref,
                    tool_name,
                    args,
                    PHONE_OUTBOUND_TIMEOUT,
                    "call reply_sms failed",
                ) {
                    Ok(_) => {
                        let mut resp = JsonObject::new();
                        resp.push("ok", JsonValue::Bool(true));
                        resp.push("action", JsonValue::Str("reply_sms".to_string()));
                        HttpResponse::json(200, &resp.into_value())
                    }
                    Err(resp) => resp,
                }
            }
            _ => HttpResponse::json_error(
                400,
                "action must be mute_ringer, decline, reply_sms, or dismiss",
            ),
        }
    }

    /// `GET /v1/phone/sms/threads` (act tier)
    pub fn handle_sms_threads(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let dev = req.query_param("device_id");
        let dev_ref = dev.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let limit = req
            .query_param("limit")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(30)
            .clamp(1, 100);
        let mut args = JsonObject::new();
        args.push("limit", JsonValue::Int(limit));
        match Self::dispatch_phone_json(
            phone,
            dev_ref,
            "sms.threads",
            args.into_value(),
            PHONE_TOOL_TIMEOUT,
            "could not load SMS threads",
        ) {
            Ok(parsed) => HttpResponse::json(200, &parsed),
            Err(resp) => resp,
        }
    }

    /// `GET /v1/phone/sms/messages` (act tier)
    pub fn handle_sms_messages(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let dev = req.query_param("device_id");
        let dev_ref = dev.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let thread_id = req.query_param("thread_id").unwrap_or_default();
        let thread_id = thread_id.trim();
        if thread_id.is_empty() {
            return HttpResponse::json_error(400, "thread_id query parameter is required");
        }
        let limit = req
            .query_param("limit")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(50)
            .clamp(1, 200);
        let mut args = JsonObject::new();
        args.push("thread_id", JsonValue::Str(thread_id.to_string()));
        args.push("limit", JsonValue::Int(limit));
        if let Some(before) = req
            .query_param("before_ms")
            .and_then(|s| s.trim().parse::<i64>().ok())
        {
            args.push("before_ms", JsonValue::Int(before));
        }
        match Self::dispatch_phone_json(
            phone,
            dev_ref,
            "sms.thread",
            args.into_value(),
            PHONE_TOOL_TIMEOUT,
            "could not load SMS thread messages",
        ) {
            Ok(parsed) => HttpResponse::json(200, &parsed),
            Err(resp) => resp,
        }
    }

    /// `POST /v1/phone/sms/send` (act tier)
    pub fn handle_sms_send(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let dev = val.get_str("device_id").trim().to_string();
        let dev_ref = (!dev.is_empty()).then_some(dev.as_str());
        let to = val.get_str("to").trim().to_string();
        let text = {
            let t = val.get_str("text");
            if t.is_empty() {
                val.get_str("body").to_string()
            } else {
                t.to_string()
            }
        };
        if to.is_empty() || text.trim().is_empty() {
            return HttpResponse::json_error(400, "to and text are required");
        }
        if text.len() > MAX_SMS_TEXT_BYTES {
            return HttpResponse::json_error(413, "SMS text exceeds 4 KiB limit");
        }
        // Redact SMS message body from logs.
        log_act("phone-sms-send", &format!("to={to}"));
        let mut args = JsonObject::new();
        args.push("to", JsonValue::Str(to.clone()));
        args.push("body", JsonValue::Str(text));
        match Self::dispatch_phone_json(
            phone,
            dev_ref,
            "sms.send",
            args.into_value(),
            PHONE_OUTBOUND_TIMEOUT,
            "could not send SMS",
        ) {
            Ok(parsed) => {
                let mut resp = JsonObject::new();
                resp.push("ok", JsonValue::Bool(true));
                resp.push("to", JsonValue::Str(to));
                resp.push("result", parsed);
                HttpResponse::json(200, &resp.into_value())
            }
            Err(resp) => resp,
        }
    }

    /// `GET /v1/phone/contacts` (act tier)
    pub fn handle_contacts(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let dev = req.query_param("device_id");
        let dev_ref = dev.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let q = req.query_param("q").unwrap_or_default();
        let q_trimmed = q.trim();
        let limit = req
            .query_param("limit")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(50)
            .clamp(1, 200);
        let offset = req
            .query_param("offset")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0)
            .max(0);

        let (tool, args) = if !q_trimmed.is_empty() {
            let mut a = JsonObject::new();
            a.push("query", JsonValue::Str(q_trimmed.to_string()));
            ("contacts.search", a.into_value())
        } else {
            let mut a = JsonObject::new();
            a.push("limit", JsonValue::Int(limit));
            a.push("offset", JsonValue::Int(offset));
            ("contacts.list", a.into_value())
        };

        match Self::dispatch_phone_json(
            phone,
            dev_ref,
            tool,
            args,
            PHONE_TOOL_TIMEOUT,
            "could not load contacts",
        ) {
            Ok(parsed) => HttpResponse::json(200, &parsed),
            Err(resp) => resp,
        }
    }

    /// `GET /v1/pausemusic` (read tier)
    pub fn handle_pausemusic_get(&self) -> HttpResponse {
        HttpResponse::json(200, &self.pause_music.status().to_json_value())
    }

    /// `POST /v1/pausemusic` (act tier)
    pub fn handle_pausemusic_post(&self, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let obj = match val.as_object() {
            Some(o) => o,
            None => return HttpResponse::json_error(400, "JSON object is required"),
        };
        let enabled = obj.get_opt_bool("enabled");
        let resume = obj.get_opt_bool("resume_after_call");
        if enabled.is_none() && resume.is_none() {
            return HttpResponse::json_error(400, "enabled or resume_after_call is required");
        }
        self.pause_music.set_config(enabled, resume);
        let status = self.pause_music.status();
        log_act(
            "pausemusic",
            &format!(
                "enabled={} resume={}",
                status.enabled, status.resume_after_call
            ),
        );
        HttpResponse::json(200, &status.to_json_value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pair::Store;
    use crate::phone::{PhoneCall, PhoneTool};
    use crate::sampler::Sampler;
    use crate::server::Server;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct MockMediaPauseOps {
        playing: Mutex<Vec<String>>,
        paused_calls: Mutex<Vec<Vec<String>>>,
        resumed_calls: Mutex<Vec<Vec<String>>>,
        still_paused: Mutex<Vec<String>>,
    }

    impl MockMediaPauseOps {
        fn new(playing: &[&str]) -> Self {
            Self {
                playing: Mutex::new(playing.iter().map(|s| s.to_string()).collect()),
                paused_calls: Mutex::new(Vec::new()),
                resumed_calls: Mutex::new(Vec::new()),
                still_paused: Mutex::new(Vec::new()),
            }
        }
    }

    impl MediaPauseOps for MockMediaPauseOps {
        fn pause_playing(&self) -> Vec<String> {
            let active = self.playing.lock().unwrap().clone();
            self.paused_calls.lock().unwrap().push(active.clone());
            *self.still_paused.lock().unwrap() = active.clone();
            self.playing.lock().unwrap().clear();
            active
        }

        fn resume_if_still_paused(&self, players: &[String]) -> Vec<String> {
            let mut still = self.still_paused.lock().unwrap();
            let resumed: Vec<String> = players
                .iter()
                .filter(|p| still.contains(p))
                .cloned()
                .collect();
            still.retain(|p| !resumed.contains(p));
            self.resumed_calls.lock().unwrap().push(resumed.clone());
            resumed
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let d = std::env::temp_dir().join(format!(
            "macagent-comms-{}-{}-{}",
            name,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn test_server(prefix: &str, ops: Arc<dyn MediaPauseOps>) -> (Arc<Server>, String, PathBuf) {
        let dir = temp_dir(prefix);
        let store = Arc::new(Store::new(dir.clone()));
        let tok = store.ensure_token().unwrap();
        let sampler = Sampler::new(Duration::from_secs(60), "", "", Vec::new(), None);
        let comms = Arc::new(CommsState::with_media_ops(ops));
        let srv = Server::new(sampler, store, "", "").with_comms(comms);
        (srv, tok, dir)
    }

    #[test]
    fn test_pausemusic_state_machine() {
        let ops = Arc::new(MockMediaPauseOps::new(&["Spotify"]));
        let ctrl = PauseMusicController::new(Arc::clone(&ops) as Arc<dyn MediaPauseOps>);

        // Default is disabled: call transitions do nothing.
        ctrl.on_call_state("ringing");
        ctrl.on_call_state("idle");
        assert!(ops.paused_calls.lock().unwrap().is_empty());
        assert!(ops.resumed_calls.lock().unwrap().is_empty());
        assert!(!ctrl.status().paused_by_call);

        // Enable: ringing pauses Spotify; offhook keeps it paused; idle resumes it.
        ctrl.set_config(Some(true), Some(true));
        ctrl.on_call_state("ringing");
        assert!(ctrl.status().paused_by_call);
        assert_eq!(ctrl.status().paused_players, vec!["Spotify".to_string()]);

        // Answering call (offhook) must NOT re-probe or clear paused_players.
        ctrl.on_call_state("offhook");
        assert!(ctrl.status().paused_by_call);
        assert_eq!(ops.paused_calls.lock().unwrap().len(), 1);

        ctrl.on_call_state("idle");
        assert!(!ctrl.status().paused_by_call);
        assert!(ctrl.status().paused_players.is_empty());
        assert_eq!(
            *ops.resumed_calls.lock().unwrap(),
            vec![vec!["Spotify".to_string()]]
        );

        // Idle when nothing was paused by pausemusic must NOT start playback.
        ctrl.on_call_state("idle");
        assert_eq!(ops.resumed_calls.lock().unwrap().len(), 1);

        // If user manually resumed mid-call, idle leaves it alone.
        *ops.playing.lock().unwrap() = vec!["Music".to_string()];
        ctrl.on_call_state("ringing");
        assert!(ctrl.status().paused_by_call);
        ops.still_paused.lock().unwrap().clear(); // simulate user manually hitting play
        ctrl.on_call_state("idle");
        assert!(!ctrl.status().paused_by_call);
        assert_eq!(
            *ops.resumed_calls.lock().unwrap().last().unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn test_slice2_auth_and_phone_events_notifications_telephony() {
        let ops = Arc::new(MockMediaPauseOps::new(&["Music"]));
        let (srv, tok, dir) = test_server("events", ops);

        // Unauthenticated act endpoints reject with 401.
        for (method, path) in [
            ("GET", "/v1/phone/notifications"),
            ("POST", "/v1/phone/notifications/action"),
            ("POST", "/v1/phone/call-action"),
            ("GET", "/v1/phone/sms/threads"),
            ("GET", "/v1/phone/sms/messages?thread_id=1"),
            ("POST", "/v1/phone/sms/send"),
            ("GET", "/v1/phone/contacts"),
            ("POST", "/v1/pausemusic"),
        ] {
            let resp = srv.handle(&HttpRequest::new_test(method, path, "{}"));
            assert_eq!(resp.status, 401, "{method} {path}");
        }

        // Enable pausemusic via POST /v1/pausemusic.
        let pm_resp = srv.handle(
            &HttpRequest::new_test("POST", "/v1/pausemusic", r#"{"enabled":true}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(pm_resp.status, 200);
        assert!(srv.comms.pause_music.status().enabled);

        // Post notification.posted + telephony.state events.
        let ev_body = r#"{
            "device_id": "pixel-1",
            "events": [
                {
                    "type": "notification.posted",
                    "payload": {
                        "key": "0|com.slack|1",
                        "app": "Slack",
                        "package": "com.slack",
                        "title": "Alice",
                        "text": "Secret ping body",
                        "when": "2026-12-08T01:00:00Z",
                        "can_reply": true
                    }
                },
                {
                    "type": "telephony.state",
                    "payload": {
                        "state": "ringing",
                        "number": "+15550101234",
                        "name": "Alice Smith"
                    }
                }
            ]
        }"#;
        let ev_resp = srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/events", ev_body)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(ev_resp.status, 200);
        let ev_json = JsonValue::parse(&ev_resp.body_string()).unwrap();
        assert_eq!(ev_json.get_i64("processed"), 2);

        // Ring buffer serves notification.
        let notifs_resp = srv.handle(
            &HttpRequest::new_test("GET", "/v1/phone/notifications", "")
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(notifs_resp.status, 200);
        let notifs_json = JsonValue::parse(&notifs_resp.body_string()).unwrap();
        assert_eq!(notifs_json.get_i64("count"), 1);
        assert_eq!(
            notifs_json
                .get("notifications")
                .unwrap()
                .as_array()
                .unwrap()[0]
                .get_str("title"),
            "Alice"
        );

        // GET /v1/phone exposes call_state, and pausemusic paused Music.
        let phone_json = JsonValue::parse(
            &srv.handle(&HttpRequest::new_test("GET", "/v1/phone", ""))
                .body_string(),
        )
        .unwrap();
        assert_eq!(
            phone_json.get("call_state").unwrap().get_str("state"),
            "ringing"
        );
        assert_eq!(
            phone_json.get("call_state").unwrap().get_str("name"),
            "Alice Smith"
        );
        assert!(srv.comms.pause_music.status().paused_by_call);

        // Notification removal drops from ring buffer.
        let rm_resp = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/events",
                r#"{"device_id":"pixel-1","events":[{"type":"notification.removed","payload":{"key":"0|com.slack|1"}}]}"#,
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(rm_resp.status, 200);
        assert!(srv.comms.list_buffered_notifications(None).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_slice2_bridge_proxies_sms_contacts_notifications_calls() {
        let ops = Arc::new(MockMediaPauseOps::new(&[]));
        let (srv, tok, dir) = test_server("bridge", ops);
        srv.phone.set_tools_for_test(vec![PhoneTool {
            name: "phone.telephony.action".to_string(),
            description: String::new(),
            input_schema: JsonValue::Null,
            tier: "outbound".to_string(),
        }]);
        let seen_tools: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen_tools);
        srv.phone.attach_fake_phone_for_test(move |call: &PhoneCall| {
            seen_clone.lock().unwrap().push(call.tool.clone());
            match call.tool.as_str() {
                "sms.threads" => (
                    r#"{"threads":[{"thread_id":"12","address":"+15551112222","contact_name":"Bob","snippet":"Hey","date":"2026-12-08T01:00:00Z","unread_count":1}],"count":1}"#.to_string(),
                    false,
                ),
                "sms.thread" => (
                    r#"{"thread_id":"12","messages":[{"id":"m1","kind":"sms","address":"+15551112222","body":"Hey","date":"2026-12-08T01:00:00Z","direction":"incoming","read":true}],"count":1}"#.to_string(),
                    false,
                ),
                "sms.send" => (r#"{"sent":true,"to":"+15551112222","parts":1}"#.to_string(), false),
                "contacts.search" => (
                    r#"{"contacts":[{"name":"Bob","numbers":["+15551112222"],"emails":[]}],"count":1}"#.to_string(),
                    false,
                ),
                "contacts.list" => (
                    r#"{"contacts":[{"id":"1","name":"Bob","numbers":["+15551112222"],"emails":[]}],"count":1}"#.to_string(),
                    false,
                ),
                "notifications.reply" => (r#"{"replied":true}"#.to_string(), false),
                "notifications.dismiss" => (r#"{"dismissed":"k1"}"#.to_string(), false),
                "phone.telephony.action" => (r#"{"ok":true}"#.to_string(), false),
                _ => ("{}".to_string(), false),
            }
        });

        let auth = format!("Bearer {tok}");
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test("GET", "/v1/phone/sms/threads?limit=10", "")
                    .with_header("Authorization", &auth)
            )
            .status,
            200
        );
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test("GET", "/v1/phone/sms/messages?thread_id=12", "")
                    .with_header("Authorization", &auth)
            )
            .status,
            200
        );
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test("GET", "/v1/phone/sms/messages", "")
                    .with_header("Authorization", &auth)
            )
            .status,
            400
        );
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test(
                    "POST",
                    "/v1/phone/sms/send",
                    r#"{"to":"+15551112222","text":"On my way"}"#
                )
                .with_header("Authorization", &auth)
            )
            .status,
            200
        );
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test("GET", "/v1/phone/contacts?q=Bob", "")
                    .with_header("Authorization", &auth)
            )
            .status,
            200
        );
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test("GET", "/v1/phone/contacts", "")
                    .with_header("Authorization", &auth)
            )
            .status,
            200
        );
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test(
                    "POST",
                    "/v1/phone/notifications/action",
                    r#"{"key":"k1","action":"reply","text":"Got it"}"#
                )
                .with_header("Authorization", &auth)
            )
            .status,
            200
        );
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test(
                    "POST",
                    "/v1/phone/notifications/action",
                    r#"{"key":"k1","action":"dismiss"}"#
                )
                .with_header("Authorization", &auth)
            )
            .status,
            200
        );
        assert_eq!(
            srv.handle(
                &HttpRequest::new_test(
                    "POST",
                    "/v1/phone/call-action",
                    r#"{"action":"mute_ringer"}"#
                )
                .with_header("Authorization", &auth)
            )
            .status,
            200
        );

        let calls = seen_tools.lock().unwrap().clone();
        for expected in [
            "sms.threads",
            "sms.thread",
            "sms.send",
            "contacts.search",
            "contacts.list",
            "notifications.reply",
            "notifications.dismiss",
            "phone.telephony.action",
        ] {
            assert!(
                calls.contains(&expected.to_string()),
                "missing {expected} in {calls:?}"
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
