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

//! Slice 3 Presenter Mode (`POST /v1/presenter`), Keep Mac Awake
//! (`GET/POST /v1/inhibit`, `screensaver-inhibit`), and Phone Lock (`POST /v1/phone/lock`).

use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};
use vitruvian_remote_macagent_metrics::Timestamp;

use crate::continuity::ContinuityState;
use crate::http_util::{log_act, HttpRequest, HttpResponse};
use crate::media::dispatch_phone_json;
use crate::phone::PhoneBridge;

pub const MAX_INHIBIT_TTL_SECONDS: i64 = 28_800; // 8 hours
pub const DEFAULT_INHIBIT_TTL_SECONDS: i64 = 3_600; // 1 hour
pub const MAX_INHIBIT_REASONS: usize = 16;

pub const VALID_PRESENTER_ACTIONS: &[&str] = &[
    "pointer_move",
    "pointer_hide",
    "next",
    "prev",
    "blank",
    "start",
    "stop",
];

// ---------------------------------------------------------------------------
// Presenter Mode
// ---------------------------------------------------------------------------

pub trait PresenterOps: Send + Sync {
    fn dispatch_key(&self, action: &str) -> Result<(), String>;
}

pub struct RealPresenterOps;

impl PresenterOps for RealPresenterOps {
    fn dispatch_key(&self, action: &str) -> Result<(), String> {
        let key_code = match action {
            "next" => 124, // Right Arrow
            "prev" => 123, // Left Arrow
            "blank" => 11, // 'b' (Keynote / PowerPoint / Google Slides blank screen)
            "start" => 96, // F5
            "stop" => 53,  // Escape
            other => return Err(format!("no key mapping for presenter action {other:?}")),
        };
        let script = format!(r#"tell application "System Events" to key code {key_code}"#);
        let out = Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if err.contains("not allowed") || err.contains("1002") || err.contains("accessibility")
            {
                return Err(
                    "Accessibility permission is required to send presenter keys — System Settings → Privacy & Security → Accessibility"
                        .to_string(),
                );
            }
            return Err(if err.is_empty() {
                "osascript failed".to_string()
            } else {
                err
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresenterSnapshot {
    pub active: bool,
    pub pointer_visible: bool,
    pub x: f64,
    pub y: f64,
}

impl Default for PresenterSnapshot {
    fn default() -> Self {
        Self {
            active: false,
            pointer_visible: false,
            x: 0.5,
            y: 0.5,
        }
    }
}

impl PresenterSnapshot {
    pub fn to_json_value(&self, action: &str) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("ok", JsonValue::Bool(true));
        m.push("action", JsonValue::Str(action.to_string()));
        m.push("active", JsonValue::Bool(self.active));
        m.push("pointer_visible", JsonValue::Bool(self.pointer_visible));
        m.push("x", JsonValue::Float(self.x));
        m.push("y", JsonValue::Float(self.y));
        m.into_value()
    }
}

// ---------------------------------------------------------------------------
// Keep Mac Awake (`screensaver-inhibit`)
// ---------------------------------------------------------------------------

pub trait InhibitGuard: Send + Sync {
    fn stop(&mut self);
}

pub trait InhibitOps: Send + Sync {
    fn start(&self) -> Result<Box<dyn InhibitGuard>, String>;
}

struct CaffeinateGuard {
    child: Option<Child>,
}

impl InhibitGuard for CaffeinateGuard {
    fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for CaffeinateGuard {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct RealInhibitOps;

impl InhibitOps for RealInhibitOps {
    fn start(&self) -> Result<Box<dyn InhibitGuard>, String> {
        let pid = std::process::id().to_string();
        let child = Command::new("/usr/bin/caffeinate")
            .args(["-d", "-i", "-w", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("could not spawn caffeinate: {e}"))?;
        Ok(Box::new(CaffeinateGuard { child: Some(child) }))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InhibitStatus {
    pub active: bool,
    pub reasons: Vec<String>,
    pub expires_at: Option<String>,
}

impl InhibitStatus {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("active", JsonValue::Bool(self.active));
        m.push(
            "reasons",
            JsonValue::Array(
                self.reasons
                    .iter()
                    .map(|r| JsonValue::Str(r.clone()))
                    .collect(),
            ),
        );
        match &self.expires_at {
            Some(ts) => m.push("expires_at", JsonValue::Str(ts.clone())),
            None => m.push("expires_at", JsonValue::Null),
        }
        m.into_value()
    }
}

struct InhibitInner {
    active: bool,
    reasons: Vec<String>,
    deadline: Option<Instant>,
    expires_at: Option<String>,
    guard: Option<Box<dyn InhibitGuard>>,
    generation: u64,
}

impl Default for InhibitInner {
    fn default() -> Self {
        Self {
            active: false,
            reasons: Vec::new(),
            deadline: None,
            expires_at: None,
            guard: None,
            generation: 0,
        }
    }
}

pub struct InhibitController {
    ops: Arc<dyn InhibitOps>,
    inner: Arc<(Mutex<InhibitInner>, Condvar)>,
}

impl Default for InhibitController {
    fn default() -> Self {
        Self::new(Arc::new(RealInhibitOps))
    }
}

impl InhibitController {
    pub fn new(ops: Arc<dyn InhibitOps>) -> Self {
        Self {
            ops,
            inner: Arc::new((Mutex::new(InhibitInner::default()), Condvar::new())),
        }
    }

    pub fn status(&self) -> InhibitStatus {
        let (lock, _) = &*self.inner;
        let mut g = lock.lock().unwrap();
        Self::expire_if_needed(&mut g);
        InhibitStatus {
            active: g.active,
            reasons: g.reasons.clone(),
            expires_at: g.expires_at.clone(),
        }
    }

    pub fn set_enabled(
        &self,
        enabled: bool,
        reason: Option<&str>,
        ttl_seconds: Option<i64>,
    ) -> Result<InhibitStatus, String> {
        let clean_reason = reason
            .map(|s| {
                s.trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(120)
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty());

        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap();
        Self::expire_if_needed(&mut g);

        if enabled {
            let ttl_sec = match ttl_seconds {
                Some(v) if v <= 0 => return Err("ttl_seconds must be positive".to_string()),
                Some(v) => v.min(MAX_INHIBIT_TTL_SECONDS),
                None => DEFAULT_INHIBIT_TTL_SECONDS,
            };
            let ttl = Duration::from_secs(ttl_sec as u64);
            let now_inst = Instant::now();
            let new_deadline = now_inst + ttl;
            if g.guard.is_none() {
                g.guard = Some(self.ops.start()?);
            }
            g.active = true;
            let r_str = clean_reason.unwrap_or_else(|| "Vitruvian Remote".to_string());
            if !g.reasons.iter().any(|existing| existing == &r_str)
                && g.reasons.len() < MAX_INHIBIT_REASONS
            {
                g.reasons.push(r_str);
            }
            let use_new = g.deadline.map_or(true, |cur| new_deadline > cur);
            if use_new {
                g.deadline = Some(new_deadline);
                let unix_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .saturating_add(ttl)
                    .as_secs() as i64;
                g.expires_at = Some(Timestamp::from_unix_secs(unix_secs).to_rfc3339());
                g.generation = g.generation.wrapping_add(1);
                let gen = g.generation;
                let pair = Arc::clone(&self.inner);
                std::thread::spawn(move || {
                    let (lk, cv) = &*pair;
                    let mut guard = lk.lock().unwrap();
                    while guard.active && guard.generation == gen {
                        let Some(dl) = guard.deadline else { break };
                        let now = Instant::now();
                        if now >= dl {
                            Self::clear_inner(&mut guard);
                            break;
                        }
                        let wait = dl.saturating_duration_since(now);
                        let (next_g, _) = cv.wait_timeout(guard, wait).unwrap();
                        guard = next_g;
                    }
                });
            }
        } else {
            match clean_reason {
                Some(r) if g.reasons.len() > 1 => {
                    g.reasons.retain(|existing| existing != &r);
                }
                _ => {
                    Self::clear_inner(&mut g);
                }
            }
            cvar.notify_all();
        }

        Ok(InhibitStatus {
            active: g.active,
            reasons: g.reasons.clone(),
            expires_at: g.expires_at.clone(),
        })
    }

    fn expire_if_needed(g: &mut InhibitInner) {
        if g.active {
            if let Some(dl) = g.deadline {
                if Instant::now() >= dl {
                    Self::clear_inner(g);
                }
            }
        }
    }

    fn clear_inner(g: &mut InhibitInner) {
        g.active = false;
        g.reasons.clear();
        g.deadline = None;
        g.expires_at = None;
        g.generation = g.generation.wrapping_add(1);
        if let Some(mut guard) = g.guard.take() {
            guard.stop();
        }
    }
}

impl Drop for InhibitController {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.inner;
        if let Ok(mut g) = lock.lock() {
            Self::clear_inner(&mut g);
            cvar.notify_all();
        }
    }
}

// ---------------------------------------------------------------------------
// Unified Presenter & Inhibit HTTP Handler State
// ---------------------------------------------------------------------------

pub struct PresenterAndInhibitState {
    presenter_ops: Arc<dyn PresenterOps>,
    presenter: Mutex<PresenterSnapshot>,
    pub inhibit: InhibitController,
}

impl Default for PresenterAndInhibitState {
    fn default() -> Self {
        Self::new()
    }
}

impl PresenterAndInhibitState {
    pub fn new() -> Self {
        Self {
            presenter_ops: Arc::new(RealPresenterOps),
            presenter: Mutex::new(PresenterSnapshot::default()),
            inhibit: InhibitController::default(),
        }
    }

    pub fn with_ops(
        presenter_ops: Arc<dyn PresenterOps>,
        inhibit_ops: Arc<dyn InhibitOps>,
    ) -> Self {
        Self {
            presenter_ops,
            presenter: Mutex::new(PresenterSnapshot::default()),
            inhibit: InhibitController::new(inhibit_ops),
        }
    }

    /// `POST /v1/presenter` (act tier)
    pub fn handle_presenter_post(
        &self,
        continuity: &ContinuityState,
        req: &HttpRequest,
    ) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(obj) = val.as_object() else {
            return HttpResponse::json_error(400, "JSON object is required");
        };
        let action = obj.get_str("action").trim().to_ascii_lowercase();
        if !VALID_PRESENTER_ACTIONS.contains(&action.as_str()) {
            return HttpResponse::json_error(
                400,
                "action must be pointer_move, pointer_hide, next, prev, blank, start, or stop",
            );
        }

        let snap = match action.as_str() {
            "pointer_move" => {
                let x_opt = obj.get("x").and_then(|v| v.as_f64());
                let y_opt = obj.get("y").and_then(|v| v.as_f64());
                let dx_opt = obj.get("dx").and_then(|v| v.as_f64());
                let dy_opt = obj.get("dy").and_then(|v| v.as_f64());
                if let (Some(x), Some(y)) = (x_opt, y_opt) {
                    if !x.is_finite() || !y.is_finite() {
                        return HttpResponse::json_error(400, "x and y must be finite numbers");
                    }
                    let mut p = self.presenter.lock().unwrap();
                    p.active = true;
                    p.pointer_visible = true;
                    p.x = x.clamp(0.0, 1.0);
                    p.y = y.clamp(0.0, 1.0);
                    p.clone()
                } else if dx_opt.is_some() || dy_opt.is_some() {
                    let dx = dx_opt.unwrap_or(0.0);
                    let dy = dy_opt.unwrap_or(0.0);
                    if !dx.is_finite() || !dy.is_finite() {
                        return HttpResponse::json_error(400, "dx and dy must be finite numbers");
                    }
                    let mut p = self.presenter.lock().unwrap();
                    p.active = true;
                    p.pointer_visible = true;
                    p.x = (p.x + dx).clamp(0.0, 1.0);
                    p.y = (p.y + dy).clamp(0.0, 1.0);
                    p.clone()
                } else {
                    return HttpResponse::json_error(
                        400,
                        "x/y or dx/dy is required for pointer_move",
                    );
                }
            }
            "pointer_hide" => {
                let mut p = self.presenter.lock().unwrap();
                p.pointer_visible = false;
                p.clone()
            }
            "start" => {
                if let Err(e) = self.presenter_ops.dispatch_key("start") {
                    return HttpResponse::json_error(503, &e);
                }
                let mut p = self.presenter.lock().unwrap();
                p.active = true;
                p.clone()
            }
            "stop" => {
                if let Err(e) = self.presenter_ops.dispatch_key("stop") {
                    return HttpResponse::json_error(503, &e);
                }
                let mut p = self.presenter.lock().unwrap();
                p.active = false;
                p.pointer_visible = false;
                p.clone()
            }
            key_action @ ("next" | "prev" | "blank") => {
                if let Err(e) = self.presenter_ops.dispatch_key(key_action) {
                    return HttpResponse::json_error(503, &e);
                }
                let mut p = self.presenter.lock().unwrap();
                p.active = true;
                p.clone()
            }
            _ => unreachable!(),
        };

        log_act("presenter", &action);
        let payload = snap.to_json_value(&action);
        continuity.emit_mac_event("presenter", &payload.to_json_string());
        HttpResponse::json(200, &payload)
    }

    /// `GET /v1/inhibit` (read tier)
    pub fn handle_inhibit_get(&self) -> HttpResponse {
        HttpResponse::json(200, &self.inhibit.status().to_json_value())
    }

    /// `POST /v1/inhibit` (act tier)
    pub fn handle_inhibit_post(
        &self,
        continuity: &ContinuityState,
        req: &HttpRequest,
    ) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(obj) = val.as_object() else {
            return HttpResponse::json_error(400, "JSON object is required");
        };
        let Some(enabled) = obj.get_opt_bool("enabled") else {
            return HttpResponse::json_error(400, "enabled is required");
        };
        let reason = obj.get_opt_str("reason");
        let ttl = obj.get("ttl_seconds").and_then(|v| v.as_i64());
        match self.inhibit.set_enabled(enabled, reason.as_deref(), ttl) {
            Ok(st) => {
                log_act("inhibit", &format!("enabled={}", st.active));
                continuity.emit_mac_event("inhibit.changed", &st.to_json_value().to_json_string());
                HttpResponse::json(200, &st.to_json_value())
            }
            Err(e) if e.contains("ttl_seconds") => HttpResponse::json_error(400, &e),
            Err(e) => HttpResponse::json_error(500, &e),
        }
    }

    /// `POST /v1/phone/lock` (act tier)
    pub fn handle_phone_lock(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let dev = if req.body.is_empty() {
            None
        } else {
            match req.json() {
                Ok(v) => v
                    .as_object()
                    .and_then(|o| o.get_opt_str("device_id"))
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                Err(_) => return HttpResponse::json_error(400, "invalid JSON"),
            }
        };
        log_act("phone-lock", dev.as_deref().unwrap_or("primary"));
        dispatch_phone_json(
            phone,
            dev.as_deref(),
            "phone.lock",
            JsonValue::empty_object(),
            "could not lock phone",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pair::Store;
    use crate::sampler::Sampler;
    use crate::server::Server;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct MockPresenterOps {
        keys: Mutex<Vec<String>>,
    }

    impl MockPresenterOps {
        fn new() -> Self {
            Self {
                keys: Mutex::new(Vec::new()),
            }
        }
    }

    impl PresenterOps for MockPresenterOps {
        fn dispatch_key(&self, action: &str) -> Result<(), String> {
            self.keys.lock().unwrap().push(action.to_string());
            Ok(())
        }
    }

    struct MockInhibitGuard {
        active_count: Arc<AtomicUsize>,
        stopped: bool,
    }

    impl InhibitGuard for MockInhibitGuard {
        fn stop(&mut self) {
            if !self.stopped {
                self.stopped = true;
                self.active_count.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }

    impl Drop for MockInhibitGuard {
        fn drop(&mut self) {
            self.stop();
        }
    }

    struct MockInhibitOps {
        starts: AtomicUsize,
        active_guards: Arc<AtomicUsize>,
    }

    impl MockInhibitOps {
        fn new() -> Self {
            Self {
                starts: AtomicUsize::new(0),
                active_guards: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl InhibitOps for MockInhibitOps {
        fn start(&self) -> Result<Box<dyn InhibitGuard>, String> {
            self.starts.fetch_add(1, Ordering::SeqCst);
            self.active_guards.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(MockInhibitGuard {
                active_count: Arc::clone(&self.active_guards),
                stopped: false,
            }))
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let d = std::env::temp_dir().join(format!(
            "macagent-presenter-{}-{}-{}",
            name,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn test_presenter_and_inhibit_routes() {
        let dir = temp_dir("routes");
        let store = Arc::new(Store::new(dir.clone()));
        let tok = store.ensure_token().unwrap();
        let sampler = Sampler::new(Duration::from_secs(60), "", "", Vec::new(), None);
        let p_ops = Arc::new(MockPresenterOps::new());
        let i_ops = Arc::new(MockInhibitOps::new());
        let state = Arc::new(PresenterAndInhibitState::with_ops(
            p_ops.clone(),
            i_ops.clone(),
        ));
        let srv = Server::new(sampler, store, "", "").with_presenter(state);

        // Subscribe to /v1/events/mac to verify presenter laser events flow immediately.
        let mac_rx = srv.continuity.subscribe_mac();

        // Presenter auth & validation
        assert_eq!(
            srv.handle(&HttpRequest::new_test("POST", "/v1/presenter", "{}"))
                .status,
            401
        );
        let bad_p = HttpRequest::new_test("POST", "/v1/presenter", r#"{"action":"spin"}"#)
            .with_header("Authorization", &format!("Bearer {tok}"));
        assert_eq!(srv.handle(&bad_p).status, 400);

        // Pointer move clamps to [0, 1] and emits event.
        let mv = HttpRequest::new_test(
            "POST",
            "/v1/presenter",
            r#"{"action":"pointer_move","x":1.4,"y":-0.2}"#,
        )
        .with_header("Authorization", &format!("Bearer {tok}"));
        let r_mv = srv.handle(&mv);
        assert_eq!(r_mv.status, 200);
        let mv_json = JsonValue::parse(&r_mv.body_string()).unwrap();
        assert_eq!(mv_json.get_bool("pointer_visible"), true);
        assert!((mv_json.get_f64("x") - 1.0).abs() < 1e-6);
        assert!((mv_json.get_f64("y") - 0.0).abs() < 1e-6);

        let (ev_name, _) = mac_rx.recv_timeout(Duration::from_millis(200)).unwrap();
        assert_eq!(ev_name, "presenter");

        // Relative move
        let dmv = HttpRequest::new_test(
            "POST",
            "/v1/presenter",
            r#"{"action":"pointer_move","dx":-0.25,"dy":0.3}"#,
        )
        .with_header("Authorization", &format!("Bearer {tok}"));
        let r_dmv = srv.handle(&dmv);
        assert_eq!(r_dmv.status, 200);
        let dmv_json = JsonValue::parse(&r_dmv.body_string()).unwrap();
        assert!((dmv_json.get_f64("x") - 0.75).abs() < 1e-6);
        assert!((dmv_json.get_f64("y") - 0.3).abs() < 1e-6);

        // Slide key + stop hides pointer
        for act in ["start", "next", "blank", "stop"] {
            let req =
                HttpRequest::new_test("POST", "/v1/presenter", format!(r#"{{"action":"{act}"}}"#))
                    .with_header("Authorization", &format!("Bearer {tok}"));
            assert_eq!(srv.handle(&req).status, 200);
        }
        assert_eq!(
            *p_ops.keys.lock().unwrap(),
            vec!["start", "next", "blank", "stop"]
        );

        // Inhibit GET (read) & POST (act) with TTL clamp and clean stop
        let ig0 = srv.handle(&HttpRequest::new_test("GET", "/v1/inhibit", ""));
        assert_eq!(ig0.status, 200);
        assert_eq!(
            JsonValue::parse(&ig0.body_string())
                .unwrap()
                .get_bool("active"),
            false
        );

        let bad_ttl =
            HttpRequest::new_test("POST", "/v1/inhibit", r#"{"enabled":true,"ttl_seconds":0}"#)
                .with_header("Authorization", &format!("Bearer {tok}"));
        assert_eq!(srv.handle(&bad_ttl).status, 400);

        let inh_on = HttpRequest::new_test(
            "POST",
            "/v1/inhibit",
            r#"{"enabled":true,"reason":"Presenting","ttl_seconds":99999}"#,
        )
        .with_header("Authorization", &format!("Bearer {tok}"));
        let r_on = srv.handle(&inh_on);
        assert_eq!(r_on.status, 200);
        let on_json = JsonValue::parse(&r_on.body_string()).unwrap();
        assert_eq!(on_json.get_bool("active"), true);
        assert_eq!(i_ops.starts.load(Ordering::SeqCst), 1);
        assert_eq!(i_ops.active_guards.load(Ordering::SeqCst), 1);

        let inh_off = HttpRequest::new_test("POST", "/v1/inhibit", r#"{"enabled":false}"#)
            .with_header("Authorization", &format!("Bearer {tok}"));
        let r_off = srv.handle(&inh_off);
        assert_eq!(r_off.status, 200);
        assert_eq!(
            JsonValue::parse(&r_off.body_string())
                .unwrap()
                .get_bool("active"),
            false
        );
        assert_eq!(i_ops.active_guards.load(Ordering::SeqCst), 0);

        // Phone lock requires auth and returns 404 when no phone is connected
        assert_eq!(
            srv.handle(&HttpRequest::new_test("POST", "/v1/phone/lock", "{}"))
                .status,
            401
        );
        let lock_req = HttpRequest::new_test("POST", "/v1/phone/lock", "{}")
            .with_header("Authorization", &format!("Bearer {tok}"));
        assert_eq!(srv.handle(&lock_req).status, 404);

        let _ = fs::remove_dir_all(&dir);
    }
}
