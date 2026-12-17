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

//! Reverse-MCP phone bridge (`/v1/phone/link`, `/v1/phone/result`, `/v1/phone`).

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vitruvian_remote_macagent_metrics::{JsonMap, JsonValue, Timestamp};

use crate::http_util::{agent_log, log_act, CancelToken, HttpRequest, HttpResponse, SseSink};

pub const TIER_READ: &str = "read";
pub const TIER_ACT: &str = "act";
pub const TIER_OUTBOUND: &str = "outbound";

pub const PHONE_TOOL_TIMEOUT: Duration = Duration::from_secs(30);
pub const PHONE_OUTBOUND_TIMEOUT: Duration = Duration::from_secs(90);
pub const PHONE_PING_INTERVAL: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneTool {
    pub name: String,
    pub description: String,
    pub input_schema: JsonValue,
    pub tier: String,
}

impl PhoneTool {
    pub fn from_json(v: &JsonValue) -> Self {
        Self {
            name: v.get_str("name").to_string(),
            description: v.get_str("description").to_string(),
            input_schema: v.get("inputSchema").cloned().unwrap_or(JsonValue::Null),
            tier: v.get_str("tier").to_string(),
        }
    }

    pub fn to_mcp_json(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("name", JsonValue::from_str_val(&self.name));
        m.insert("description", JsonValue::from_str_val(&self.description));
        let schema = if self.input_schema.is_null() {
            let mut sm = JsonMap::new();
            sm.insert("type", JsonValue::from_str_val("object"));
            JsonValue::Object(sm)
        } else {
            self.input_schema.clone()
        };
        m.insert("inputSchema", schema);
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneDevice {
    pub id: String,
    pub name: String,
    pub model: String,
    pub android: String,
    /// The Vitruvian Remote version on the phone. Empty from phones older than
    /// 0.1.49, which do not send it.
    pub app_version: String,
}

impl PhoneDevice {
    pub fn from_json(v: &JsonValue) -> Self {
        let model = v.get_str("model").to_string();
        let raw_id: String = v
            .get_str("id")
            .trim()
            .chars()
            .filter(|c| c.is_ascii_graphic())
            .take(128)
            .collect();
        let id = if raw_id.is_empty() {
            format!("legacy:{}", model)
        } else {
            raw_id
        };
        let name: String = v
            .get_str("name")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        Self {
            id,
            name,
            model,
            android: v.get_str("android").to_string(),
            // Bounded and printable: it is the phone's claim, shown in a menu.
            app_version: v
                .get_str("app_version")
                .chars()
                .filter(|c| c.is_ascii_graphic())
                .take(32)
                .collect(),
        }
    }

    pub fn resolved_id(&self) -> String {
        if self.id.is_empty() {
            format!("legacy:{}", self.model)
        } else {
            self.id.clone()
        }
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        if !self.id.is_empty() {
            m.insert("id", JsonValue::from_str_val(&self.id));
        }
        if !self.name.is_empty() {
            m.insert("name", JsonValue::from_str_val(&self.name));
        }
        if !self.model.is_empty() {
            m.insert("model", JsonValue::from_str_val(&self.model));
        }
        if !self.android.is_empty() {
            m.insert("android", JsonValue::from_str_val(&self.android));
        }
        if !self.app_version.is_empty() {
            m.insert("app_version", JsonValue::from_str_val(&self.app_version));
        }
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneCall {
    pub id: String,
    pub tool: String,
    pub arguments: JsonValue,
}

impl PhoneCall {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("id", JsonValue::from_str_val(&self.id));
        m.insert("tool", JsonValue::from_str_val(&self.tool));
        if !self.arguments.is_null() {
            m.insert("arguments", self.arguments.clone());
        }
        JsonValue::Object(m)
    }

    pub fn to_json_string(&self) -> String {
        self.to_json_value().to_json_string()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneContentBlock {
    pub kind: String,
    pub text: String,
}

impl PhoneContentBlock {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("type", JsonValue::from_str_val(&self.kind));
        m.insert("text", JsonValue::from_str_val(&self.text));
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustUntil {
    Until(Timestamp),
    Always,
}

impl TrustUntil {
    pub fn parse(s: &str) -> Option<Self> {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("always") {
            return Some(Self::Always);
        }
        Timestamp::parse_rfc3339(trimmed).ok().map(Self::Until)
    }

    pub fn to_json_value(&self) -> JsonValue {
        match self {
            Self::Until(ts) => JsonValue::from_str_val(ts.to_rfc3339()),
            Self::Always => JsonValue::from_str_val("always"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneResult {
    pub id: String,
    pub content: Vec<PhoneContentBlock>,
    pub is_error: bool,
    pub trust_until: Option<TrustUntil>,
}

impl PhoneResult {
    pub fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v
            .as_object()
            .ok_or_else(|| "invalid JSON object".to_string())?;
        let id = obj.get_str("id").to_string();
        let is_error = obj.get_bool("is_error");
        let mut content = Vec::new();
        if let Some(arr) = obj.get("content").and_then(|c| c.as_array()) {
            for item in arr {
                content.push(PhoneContentBlock {
                    kind: item.get_str("type").to_string(),
                    text: item.get_str("text").to_string(),
                });
            }
        }
        let trust_until = obj
            .get("trust_until")
            .and_then(|t| t.as_str())
            .and_then(TrustUntil::parse);
        Ok(Self {
            id,
            content,
            is_error,
            trust_until,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneBattery {
    pub percent: i32,
    pub charging: bool,
    pub temperature_c: Option<f64>,
}

impl PhoneBattery {
    pub fn from_json(v: &JsonValue) -> Option<Self> {
        let obj = v.as_object()?;
        let percent = obj.get("percent")?.as_i32()?;
        let charging = obj.get_bool("charging");
        let temperature_c = obj.get("temperature_c").and_then(|x| x.as_f64());
        Some(Self {
            percent: percent.clamp(0, 100),
            charging,
            temperature_c,
        })
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("percent", JsonValue::from_i32(self.percent));
        m.insert("charging", JsonValue::from_bool(self.charging));
        if let Some(t) = self.temperature_c {
            m.insert("temperature_c", JsonValue::from_f64(t));
        }
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneConnectivity {
    pub kind: String,
    pub name: String,
    pub signal_level: Option<i32>,
    pub metered: Option<bool>,
}

impl PhoneConnectivity {
    pub fn from_json(v: &JsonValue) -> Option<Self> {
        let obj = v.as_object()?;
        let kind = obj
            .get_str("type")
            .trim()
            .chars()
            .take(32)
            .collect::<String>();
        if kind.is_empty() {
            return None;
        }
        let name = obj
            .get_str("name")
            .trim()
            .chars()
            .take(64)
            .collect::<String>();
        let signal_level = obj
            .get("signal_level")
            .and_then(|x| x.as_i32())
            .map(|s| s.clamp(0, 4));
        let metered = obj.get_opt_bool("metered");
        Some(Self {
            kind,
            name,
            signal_level,
            metered,
        })
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("type", JsonValue::from_str_val(&self.kind));
        if !self.name.is_empty() {
            m.insert("name", JsonValue::from_str_val(&self.name));
        }
        if let Some(sig) = self.signal_level {
            m.insert("signal_level", JsonValue::from_i32(sig));
        }
        if let Some(metered) = self.metered {
            m.insert("metered", JsonValue::from_bool(metered));
        }
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneCallState {
    pub state: String,
    pub number: String,
    pub name: String,
    pub updated_at: Option<Timestamp>,
}

impl PhoneCallState {
    pub fn from_json(v: &JsonValue) -> Option<Self> {
        let obj = v.as_object()?;
        let state = obj.get_str("state").trim().to_ascii_lowercase();
        if !matches!(state.as_str(), "idle" | "ringing" | "offhook") {
            return None;
        }
        let number: String = obj
            .get_str("number")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        let name: String = obj
            .get_str("name")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(128)
            .collect();
        Some(Self {
            state,
            number,
            name,
            updated_at: Some(Timestamp::now()),
        })
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("state", JsonValue::from_str_val(&self.state));
        if !self.number.is_empty() {
            m.insert("number", JsonValue::from_str_val(&self.number));
        }
        if !self.name.is_empty() {
            m.insert("name", JsonValue::from_str_val(&self.name));
        }
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneDeviceStatus {
    pub id: String,
    pub name: String,
    pub model: String,
    pub android: String,
    pub app_version: String,
    pub connected: bool,
    pub since: Option<Timestamp>,
    pub trust_until: Option<TrustUntil>,
    pub tools: Vec<String>,
    pub capabilities: Vec<String>,
    pub hub_active: bool,
    pub battery: Option<PhoneBattery>,
    pub connectivity: Option<PhoneConnectivity>,
    pub call_state: Option<PhoneCallState>,
}

impl PhoneDeviceStatus {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("id", JsonValue::from_str_val(&self.id));
        m.insert("name", JsonValue::from_str_val(&self.name));
        m.insert("model", JsonValue::from_str_val(&self.model));
        m.insert("android", JsonValue::from_str_val(&self.android));
        m.insert("app_version", JsonValue::from_str_val(&self.app_version));
        m.insert("connected", JsonValue::from_bool(self.connected));
        match &self.since {
            Some(ts) => m.insert("since", JsonValue::from_str_val(ts.to_rfc3339())),
            None => m.insert("since", JsonValue::Null),
        }
        match &self.trust_until {
            Some(tu) => m.insert("trust_until", tu.to_json_value()),
            None => m.insert("trust_until", JsonValue::Null),
        }
        m.insert(
            "tools",
            JsonValue::Array(
                self.tools
                    .iter()
                    .map(|t| JsonValue::from_str_val(t))
                    .collect(),
            ),
        );
        m.insert(
            "capabilities",
            JsonValue::Array(
                self.capabilities
                    .iter()
                    .map(|c| JsonValue::from_str_val(c))
                    .collect(),
            ),
        );
        m.insert("hub_active", JsonValue::from_bool(self.hub_active));
        if let Some(bat) = &self.battery {
            m.insert("battery", bat.to_json_value());
        }
        if let Some(conn) = &self.connectivity {
            m.insert("connectivity", conn.to_json_value());
        }
        if let Some(cs) = &self.call_state {
            m.insert("call_state", cs.to_json_value());
        }
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneTelemetry {
    pub battery: Option<PhoneBattery>,
    pub connectivity: Option<PhoneConnectivity>,
    pub call_state: Option<PhoneCallState>,
    pub updated_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhoneStatus {
    pub connected: bool,
    pub device: Option<PhoneDevice>,
    pub since: Option<Timestamp>,
    pub trust_until: Option<TrustUntil>,
    pub tools: Vec<String>,
    /// What the last linked phone said it can do, e.g. `a2ui`.
    pub capabilities: Vec<String>,
    pub battery: Option<PhoneBattery>,
    pub connectivity: Option<PhoneConnectivity>,
    pub call_state: Option<PhoneCallState>,
    pub devices: Vec<PhoneDeviceStatus>,
}

impl PhoneStatus {
    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("connected", JsonValue::from_bool(self.connected));
        if let Some(dev) = &self.device {
            m.insert("device", dev.to_json_value());
        }
        match &self.since {
            Some(ts) => m.insert("since", JsonValue::from_str_val(ts.to_rfc3339())),
            None => m.insert("since", JsonValue::Null),
        }
        match &self.trust_until {
            Some(tu) => m.insert("trust_until", tu.to_json_value()),
            None => m.insert("trust_until", JsonValue::Null),
        }
        m.insert(
            "tools",
            JsonValue::Array(
                self.tools
                    .iter()
                    .map(|t| JsonValue::from_str_val(t))
                    .collect(),
            ),
        );
        m.insert(
            "capabilities",
            JsonValue::Array(
                self.capabilities
                    .iter()
                    .map(|c| JsonValue::from_str_val(c))
                    .collect(),
            ),
        );
        if let Some(bat) = &self.battery {
            m.insert("battery", bat.to_json_value());
        }
        if let Some(conn) = &self.connectivity {
            m.insert("connectivity", conn.to_json_value());
        }
        if let Some(cs) = &self.call_state {
            m.insert("call_state", cs.to_json_value());
        }
        m.insert(
            "devices",
            JsonValue::Array(self.devices.iter().map(|d| d.to_json_value()).collect()),
        );
        JsonValue::Object(m)
    }
}

struct PhoneLinkState {
    id: u64,
    tx: Sender<PhoneCall>,
    cancel: CancelToken,
    device: PhoneDevice,
    since: Timestamp,
    tools: Vec<PhoneTool>,
    capabilities: Vec<String>,
    trust_until: Option<TrustUntil>,
    hub_active: bool,
    battery: Option<PhoneBattery>,
    connectivity: Option<PhoneConnectivity>,
    call_state: Option<PhoneCallState>,
}

#[derive(Default)]
struct BridgeInner {
    next_link_id: u64,
    links: HashMap<String, PhoneLinkState>,
    primary_id: Option<String>,
    seq: u64,
    inflight: HashMap<String, (String, Sender<PhoneResult>)>,
    /// What the most recently linked phone said it can do (`a2ui`, …).
    /// Kept after the link drops: the phone app is the same one when it
    /// polls again, and a newer link replaces it.
    last_capabilities: Vec<String>,
    test_tools: Vec<PhoneTool>,
    telemetry: PhoneTelemetry,
}

pub struct PhoneBridge {
    inner: Mutex<BridgeInner>,
}

impl Default for PhoneBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl PhoneBridge {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(BridgeInner::default()),
        }
    }

    pub fn set_tools_for_test(&self, tools: Vec<PhoneTool>) {
        if let Ok(mut g) = self.inner.lock() {
            g.test_tools = tools.clone();
            if let Some(pid) = g.primary_id.clone() {
                if let Some(link) = g.links.get_mut(&pid) {
                    link.tools = tools;
                }
            }
        }
    }

    /// Records what the linked phone can do. Each entry is a short lowercase
    /// word; anything else is dropped.
    pub fn set_capabilities(&self, caps: Vec<String>) {
        if let Ok(mut g) = self.inner.lock() {
            g.last_capabilities = caps.clone();
            if let Some(pid) = g.primary_id.clone() {
                if let Some(link) = g.links.get_mut(&pid) {
                    link.capabilities = caps;
                }
            }
        }
    }

    fn set_last_capabilities(&self, caps: Vec<String>) {
        if let Ok(mut g) = self.inner.lock() {
            g.last_capabilities = caps;
        }
    }

    /// Notes one capability without replacing the rest: a phone that polls an
    /// endpoint only an A2UI phone knows has shown it can draw A2UI.
    pub fn note_capability(&self, cap: &str) {
        if let Ok(mut g) = self.inner.lock() {
            if !g.last_capabilities.iter().any(|c| c == cap) {
                g.last_capabilities.push(cap.to_string());
            }
            if let Some(pid) = g.primary_id.clone() {
                if let Some(link) = g.links.get_mut(&pid) {
                    if !link.capabilities.iter().any(|c| c == cap) {
                        link.capabilities.push(cap.to_string());
                    }
                }
            }
        }
    }

    pub fn supports(&self, cap: &str) -> bool {
        self.inner
            .lock()
            .map(|g| {
                if g.links.is_empty() {
                    g.last_capabilities.iter().any(|c| c == cap)
                } else {
                    g.links
                        .values()
                        .any(|l| l.capabilities.iter().any(|c| c == cap))
                }
            })
            .unwrap_or(false)
    }

    pub fn connected(&self) -> bool {
        self.inner
            .lock()
            .map(|g| !g.links.is_empty())
            .unwrap_or(false)
    }

    pub fn dispatch(
        &self,
        tool: &str,
        args: JsonValue,
        timeout: Duration,
    ) -> Result<PhoneResult, String> {
        self.call(tool, args, timeout)
    }

    pub fn update_telemetry(
        &self,
        battery: Option<PhoneBattery>,
        connectivity: Option<PhoneConnectivity>,
    ) {
        self.update_device_telemetry(None, battery, connectivity);
    }

    pub fn update_device_telemetry(
        &self,
        device_id: Option<&str>,
        battery: Option<PhoneBattery>,
        connectivity: Option<PhoneConnectivity>,
    ) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(ref b) = battery {
                g.telemetry.battery = Some(b.clone());
            }
            if let Some(ref c) = connectivity {
                g.telemetry.connectivity = Some(c.clone());
            }
            g.telemetry.updated_at = Some(Timestamp::now());
            let target = device_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| g.primary_id.clone());
            if let Some(id) = target {
                if let Some(link) = g.links.get_mut(&id) {
                    if let Some(b) = battery {
                        link.battery = Some(b);
                    }
                    if let Some(c) = connectivity {
                        link.connectivity = Some(c);
                    }
                }
            }
        }
    }

    pub fn update_call_state(&self, device_id: Option<&str>, call_state: PhoneCallState) {
        if let Ok(mut g) = self.inner.lock() {
            g.telemetry.call_state = Some(call_state.clone());
            g.telemetry.updated_at = Some(Timestamp::now());
            let target = device_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| g.primary_id.clone());
            if let Some(id) = target {
                if let Some(link) = g.links.get_mut(&id) {
                    link.call_state = Some(call_state);
                }
            }
        }
    }

    pub fn current_call_state(&self) -> Option<PhoneCallState> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.telemetry.call_state.clone())
    }

    pub fn primary_device_id(&self) -> Option<String> {
        self.inner.lock().ok().and_then(|g| g.primary_id.clone())
    }

    pub fn device_display_name(&self, device_id: Option<&str>) -> String {
        let Ok(g) = self.inner.lock() else {
            return "Phone".to_string();
        };
        let target = device_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| g.primary_id.clone());
        if let Some(id) = target {
            if let Some(link) = g.links.get(&id) {
                if !link.device.name.is_empty() {
                    return link.device.name.clone();
                }
                if !link.device.model.is_empty() {
                    return link.device.model.clone();
                }
            }
        }
        "Phone".to_string()
    }

    pub fn has_tool(&self, device_id: Option<&str>, tool: &str) -> bool {
        let Ok(g) = self.inner.lock() else {
            return false;
        };
        if let Some(id) = device_id.map(str::trim).filter(|s| !s.is_empty()) {
            return g
                .links
                .get(id)
                .is_some_and(|l| l.tools.iter().any(|t| t.name == tool));
        }
        g.links
            .values()
            .any(|l| l.tools.iter().any(|t| t.name == tool))
            || g.test_tools.iter().any(|t| t.name == tool)
    }

    pub fn call_target(
        &self,
        device_id: Option<&str>,
        tool: &str,
        args: JsonValue,
        timeout: Duration,
    ) -> Result<PhoneResult, String> {
        if let Some(id) = device_id.map(str::trim).filter(|s| !s.is_empty()) {
            self.call_device(id, tool, args, timeout)
        } else {
            self.call(tool, args, timeout)
        }
    }

    pub fn handle_telemetry(&self, req: &HttpRequest) -> HttpResponse {
        self.handle_telemetry_with_alerts(req, None, None)
    }

    pub fn handle_telemetry_with_alerts(
        &self,
        req: &HttpRequest,
        battery_alerts: Option<&crate::rules_alerts::BatteryAlertState>,
        continuity: Option<&crate::continuity::ContinuityState>,
    ) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let bat = val.get("battery").and_then(PhoneBattery::from_json);
        let conn = val
            .get("connectivity")
            .and_then(PhoneConnectivity::from_json);
        if bat.is_none() && conn.is_none() {
            return HttpResponse::json_error(400, "battery or connectivity is required");
        }
        let dev_id = val
            .get_opt_str("device_id")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let hdr = req.header("X-Device-Id").trim();
                (!hdr.is_empty()).then(|| hdr.to_string())
            });
        self.update_device_telemetry(dev_id.as_deref(), bat.clone(), conn);
        if let (Some(b), Some(alerts), Some(cont)) = (bat, battery_alerts, continuity) {
            let dev_key = dev_id
                .as_deref()
                .map(str::to_string)
                .or_else(|| self.primary_device_id())
                .unwrap_or_default();
            let dev_name = self.device_display_name(dev_id.as_deref());
            alerts.evaluate_battery(&dev_key, &dev_name, &b, cont);
        }
        HttpResponse::json(200, &self.status().to_json_value())
    }

    pub fn status(&self) -> PhoneStatus {
        let Ok(g) = self.inner.lock() else {
            return PhoneStatus::default();
        };
        if g.links.is_empty() {
            return PhoneStatus {
                connected: false,
                device: None,
                since: None,
                trust_until: None,
                tools: Vec::new(),
                capabilities: g.last_capabilities.clone(),
                battery: g.telemetry.battery.clone(),
                connectivity: g.telemetry.connectivity.clone(),
                call_state: g.telemetry.call_state.clone(),
                devices: Vec::new(),
            };
        }
        let mut sorted: Vec<(&String, &PhoneLinkState)> = g.links.iter().collect();
        sorted.sort_by_key(|(_, l)| l.id);

        let primary_id = g.primary_id.clone();
        let devices: Vec<PhoneDeviceStatus> = sorted
            .iter()
            .map(|(dev_id, l)| {
                let is_primary = primary_id.as_deref() == Some(dev_id.as_str());
                PhoneDeviceStatus {
                    id: (*dev_id).clone(),
                    name: if l.device.name.is_empty() {
                        l.device.model.clone()
                    } else {
                        l.device.name.clone()
                    },
                    model: l.device.model.clone(),
                    android: l.device.android.clone(),
                    app_version: l.device.app_version.clone(),
                    connected: true,
                    since: Some(l.since),
                    trust_until: l.trust_until,
                    tools: l.tools.iter().map(|t| t.name.clone()).collect(),
                    capabilities: l.capabilities.clone(),
                    hub_active: l.hub_active,
                    battery: l.battery.clone().or_else(|| {
                        if is_primary {
                            g.telemetry.battery.clone()
                        } else {
                            None
                        }
                    }),
                    connectivity: l.connectivity.clone().or_else(|| {
                        if is_primary {
                            g.telemetry.connectivity.clone()
                        } else {
                            None
                        }
                    }),
                    call_state: l.call_state.clone(),
                }
            })
            .collect();

        let primary = g
            .primary_id
            .as_ref()
            .and_then(|id| g.links.get(id))
            .or_else(|| sorted.last().map(|(_, l)| *l))
            .unwrap();

        let names = primary.tools.iter().map(|t| t.name.clone()).collect();
        PhoneStatus {
            connected: true,
            device: Some(primary.device.clone()),
            since: Some(primary.since),
            trust_until: primary.trust_until,
            tools: names,
            capabilities: primary.capabilities.clone(),
            battery: g.telemetry.battery.clone(),
            connectivity: g.telemetry.connectivity.clone(),
            call_state: primary
                .call_state
                .clone()
                .or_else(|| g.telemetry.call_state.clone()),
            devices,
        }
    }

    pub fn tools_list(&self) -> Vec<PhoneTool> {
        let Ok(g) = self.inner.lock() else {
            return Vec::new();
        };
        if g.links.is_empty() {
            return Vec::new();
        }
        let primary = g
            .primary_id
            .as_ref()
            .and_then(|id| g.links.get(id))
            .or_else(|| g.links.values().max_by_key(|l| l.id));
        primary.map(|l| l.tools.clone()).unwrap_or_default()
    }

    pub fn tier_of(&self, tool: &str) -> String {
        let Ok(g) = self.inner.lock() else {
            return String::new();
        };
        if let Some(pid) = &g.primary_id {
            if let Some(l) = g.links.get(pid) {
                for t in &l.tools {
                    if t.name == tool {
                        return t.tier.clone();
                    }
                }
            }
        }
        for l in g.links.values() {
            for t in &l.tools {
                if t.name == tool {
                    return t.tier.clone();
                }
            }
        }
        for t in &g.test_tools {
            if t.name == tool {
                return t.tier.clone();
            }
        }
        String::new()
    }

    pub fn set_hub_active(&self, device_id: &str, active: bool) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(link) = g.links.get_mut(device_id) {
                link.hub_active = active;
            }
        }
    }

    pub fn set_primary(&self, device_id: &str) -> Result<PhoneStatus, String> {
        let clean = device_id.trim();
        if clean.is_empty() {
            return Err("device_id is required".to_string());
        }
        {
            let Ok(mut g) = self.inner.lock() else {
                return Err("phone not connected".to_string());
            };
            if !g.links.contains_key(clean) {
                return Err(format!("unknown or disconnected phone device_id {clean:?}"));
            }
            g.primary_id = Some(clean.to_string());
        }
        Ok(self.status())
    }

    pub fn call(
        &self,
        tool: &str,
        args: JsonValue,
        timeout: Duration,
    ) -> Result<PhoneResult, String> {
        let target_id = {
            let Ok(g) = self.inner.lock() else {
                return Err("phone not connected".to_string());
            };
            if g.links.is_empty() {
                return Err("phone not connected".to_string());
            }
            let primary_has_tool = g
                .primary_id
                .as_ref()
                .and_then(|id| g.links.get(id))
                .is_some_and(|l| l.tools.iter().any(|t| t.name == tool));
            if primary_has_tool {
                g.primary_id.clone()
            } else {
                g.links
                    .iter()
                    .filter(|(_, l)| l.tools.iter().any(|t| t.name == tool))
                    .max_by_key(|(_, l)| l.id)
                    .map(|(id, _)| id.clone())
                    .or_else(|| g.primary_id.clone())
                    .or_else(|| {
                        g.links
                            .iter()
                            .max_by_key(|(_, l)| l.id)
                            .map(|(id, _)| id.clone())
                    })
            }
        };
        let Some(dev_id) = target_id else {
            return Err("phone not connected".to_string());
        };
        self.call_device(&dev_id, tool, args, timeout)
    }

    pub fn call_device(
        &self,
        device_id: &str,
        tool: &str,
        args: JsonValue,
        timeout: Duration,
    ) -> Result<PhoneResult, String> {
        let (id, rx) = {
            let Ok(mut g) = self.inner.lock() else {
                return Err("phone not connected".to_string());
            };
            let Some(link_tx) = g.links.get(device_id).map(|l| l.tx.clone()) else {
                return Err("phone not connected".to_string());
            };
            g.seq += 1;
            let id = format!("c-{}", g.seq);
            let (res_tx, res_rx) = mpsc::channel();
            let call = PhoneCall {
                id: id.clone(),
                tool: tool.to_string(),
                arguments: args,
            };
            if link_tx.send(call).is_err() {
                return Err("phone link is busy".to_string());
            }
            g.inflight
                .insert(id.clone(), (device_id.to_string(), res_tx));
            (id, res_rx)
        };

        let result = match rx.recv_timeout(timeout) {
            Ok(res) => {
                if tool == "phone.status" && !res.is_error {
                    if let Some(updated) = read_trust_until(&res) {
                        if let Ok(mut g) = self.inner.lock() {
                            if let Some(link) = g.links.get_mut(device_id) {
                                link.trust_until = updated;
                            }
                        }
                    }
                }
                Ok(res)
            }
            Err(_) => {
                if let Ok(mut g) = self.inner.lock() {
                    g.inflight.remove(&id);
                }
                Err("phone did not answer before timeout".to_string())
            }
        };
        result
    }

    pub fn deliver(&self, res: PhoneResult) -> bool {
        let tx_opt = {
            let Ok(mut g) = self.inner.lock() else {
                return false;
            };
            let entry = g.inflight.remove(&res.id);
            if let Some((ref dev_id, _)) = entry {
                if let Some(tu) = res.trust_until {
                    if let Some(link) = g.links.get_mut(dev_id) {
                        link.trust_until = Some(tu);
                    }
                }
            }
            entry.map(|(_, tx)| tx)
        };
        if let Some(tx) = tx_opt {
            let _ = tx.send(res);
            true
        } else {
            false
        }
    }

    fn install(
        &self,
        mut dev: PhoneDevice,
        tools: Vec<PhoneTool>,
        capabilities: Vec<String>,
        cancel: CancelToken,
    ) -> (u64, String, Receiver<PhoneCall>) {
        let mut g = self.inner.lock().unwrap();
        let dev_id = dev.resolved_id();
        if dev.id.is_empty() {
            dev.id = dev_id.clone();
        }
        if let Some(old) = g.links.remove(&dev_id) {
            old.cancel.cancel();
            let mut remaining = HashMap::new();
            for (call_id, (owner, tx)) in g.inflight.drain() {
                if owner == dev_id {
                    let _ = tx.send(tool_error_result("phone reconnected"));
                } else {
                    remaining.insert(call_id, (owner, tx));
                }
            }
            g.inflight = remaining;
        }
        g.next_link_id += 1;
        let link_id = g.next_link_id;
        let (tx, rx) = mpsc::channel();
        g.links.insert(
            dev_id.clone(),
            PhoneLinkState {
                id: link_id,
                tx,
                cancel,
                device: dev,
                since: Timestamp::now(),
                tools,
                capabilities: capabilities.clone(),
                trust_until: None,
                hub_active: false,
                battery: None,
                connectivity: None,
                call_state: None,
            },
        );
        g.primary_id = Some(dev_id.clone());
        g.last_capabilities = capabilities;
        if g.links.len() == 1 {
            g.telemetry = PhoneTelemetry::default();
        }
        (link_id, dev_id, rx)
    }

    /// Drops the link for `device_id` if its `link_id` is still active. Returns
    /// false when a newer link for the same device already replaced it.
    fn unlink(&self, device_id: &str, link_id: u64) -> bool {
        let mut g = self.inner.lock().unwrap();
        if g.links.get(device_id).map(|l| l.id) != Some(link_id) {
            return false;
        }
        g.links.remove(device_id);
        let mut remaining = HashMap::new();
        for (call_id, (owner, tx)) in g.inflight.drain() {
            if owner == device_id {
                let _ = tx.send(tool_error_result("phone not connected"));
            } else {
                remaining.insert(call_id, (owner, tx));
            }
        }
        g.inflight = remaining;
        if g.primary_id.as_deref() == Some(device_id) {
            g.primary_id = g
                .links
                .iter()
                .max_by_key(|(_, l)| l.id)
                .map(|(id, _)| id.clone());
        }
        if g.links.is_empty() {
            g.telemetry = PhoneTelemetry::default();
        }
        true
    }

    /// Test-only: link a fake phone in-process. Every call is answered by
    /// `answer` (text, is_error) on a background thread.
    #[cfg(test)]
    pub fn attach_fake_phone_for_test<F>(self: &Arc<Self>, answer: F) -> u64
    where
        F: Fn(&PhoneCall) -> (String, bool) + Send + 'static,
    {
        let (link_id, _dev_id, rx) = self.install(
            PhoneDevice::default(),
            Vec::new(),
            Vec::new(),
            CancelToken::new(),
        );
        let bridge = Arc::clone(self);
        std::thread::spawn(move || {
            for call in rx {
                let (text, is_error) = answer(&call);
                bridge.deliver(PhoneResult {
                    id: call.id.clone(),
                    content: vec![PhoneContentBlock {
                        kind: "text".to_string(),
                        text,
                    }],
                    is_error,
                    trust_until: None,
                });
            }
        });
        link_id
    }

    /// Test-only: a linked phone whose stream is already gone, so sending it
    /// a call fails at once.
    #[cfg(test)]
    pub fn attach_dead_phone_for_test(self: &Arc<Self>) -> u64 {
        let (link_id, _dev_id, rx) = self.install(
            PhoneDevice::default(),
            Vec::new(),
            Vec::new(),
            CancelToken::new(),
        );
        drop(rx);
        link_id
    }
}

/// Why a phone link ended. Logged so a dropped link can be explained later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkEnd {
    /// The phone closed the connection (or the network dropped it).
    StreamEnded,
    /// A newer link from the phone took this one's place.
    Replaced,
    /// Sending a call or the hello to the phone failed.
    WriteError,
    /// The keep-alive ping could not be written.
    PingFailure,
}

impl LinkEnd {
    pub fn as_str(&self) -> &'static str {
        match self {
            LinkEnd::StreamEnded => "stream ended",
            LinkEnd::Replaced => "replaced by a new link",
            LinkEnd::WriteError => "write error",
            LinkEnd::PingFailure => "ping failure",
        }
    }
}

/// The current time in UTC to the second, e.g. `2026-11-18T16:50:03Z`.
/// Log lines that need a time start with it.
pub fn utc_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Timestamp::from_unix_secs(secs).to_rfc3339()
}

/// A link's lifetime for the log: `45s`, `12m05s`, `3h02m09s`.
pub fn format_link_duration(d: Duration) -> String {
    let total = d.as_secs();
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}h{m:02}m{s:02}s")
    } else if m > 0 {
        format!("{m}m{s:02}s")
    } else {
        format!("{s}s")
    }
}

/// Feeds calls and keep-alive pings to one linked phone until the link ends,
/// and says how it ended. Split out of `handle_phone_link` so the ping
/// interval can be shortened in tests.
fn serve_link(
    sink: &mut dyn SseSink,
    cancel: &CancelToken,
    rx: &Receiver<PhoneCall>,
    ping_interval: Duration,
) -> LinkEnd {
    if sink.write_event("hello", "{}").is_err() {
        return LinkEnd::WriteError;
    }
    let mut last_ping = Instant::now();
    loop {
        if cancel.is_cancelled() {
            return LinkEnd::StreamEnded;
        }
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(call) => {
                if sink.write_event("call", &call.to_json_string()).is_err() {
                    return LinkEnd::WriteError;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if last_ping.elapsed() >= ping_interval {
                    last_ping = Instant::now();
                    if sink.write_event("ping", "{}").is_err() {
                        return LinkEnd::PingFailure;
                    }
                }
            }
            // The sender lives in the bridge's link slot; it is dropped only
            // when another link replaces this one.
            Err(mpsc::RecvTimeoutError::Disconnected) => return LinkEnd::Replaced,
        }
    }
}

/// Runs one link from install to close, logging when it opened, when it
/// closed, why, and how long it lasted.
fn run_link(
    bridge: &PhoneBridge,
    device: PhoneDevice,
    tools: Vec<PhoneTool>,
    capabilities: Vec<String>,
    sink: &mut dyn SseSink,
    cancel: CancelToken,
    ping_interval: Duration,
) -> LinkEnd {
    // The phone names itself; cap it so a long name cannot flood the log.
    let model: String = device.model.chars().take(64).collect();
    let tool_count = tools.len();
    let (link_id, device_id, rx) = bridge.install(device, tools, capabilities, cancel.clone());
    let opened = Instant::now();
    agent_log(&format!(
        "{} phone link: open id={} device={} model={:?} tools={}",
        utc_stamp(),
        link_id,
        device_id,
        model,
        tool_count
    ));
    let mut end = serve_link(sink, &cancel, &rx, ping_interval);
    // A replaced link is cancelled by its successor, which looks like the
    // stream ending from inside the loop. The bridge knows which it was.
    if !bridge.unlink(&device_id, link_id) {
        end = LinkEnd::Replaced;
    }
    agent_log(&format!(
        "{} phone link: closed id={} reason={} lasted={}",
        utc_stamp(),
        link_id,
        end.as_str(),
        format_link_duration(opened.elapsed())
    ));
    end
}

fn tool_error_result(msg: &str) -> PhoneResult {
    PhoneResult {
        id: String::new(),
        is_error: true,
        content: vec![PhoneContentBlock {
            kind: "text".to_string(),
            text: msg.to_string(),
        }],
        trust_until: None,
    }
}

/// The link body's `capabilities`: at most 16 short lowercase words.
pub fn parse_capabilities(body: &JsonValue) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in body
        .get("capabilities")
        .and_then(|v| v.as_array())
        .unwrap_or(&[])
        .iter()
        .filter_map(|v| v.as_str())
    {
        let ok = !c.is_empty()
            && c.len() <= 32
            && c.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        if ok && !out.iter().any(|x| x == c) && out.len() < 16 {
            out.push(c.to_string());
        }
    }
    out
}

pub fn valid_tool_name(s: &str) -> bool {
    if s.is_empty() || s.len() > 64 {
        return false;
    }
    let bytes = s.as_bytes();
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'.' || *b == b'_')
}

pub fn valid_tier(t: &str) -> bool {
    matches!(t, TIER_READ | TIER_ACT | TIER_OUTBOUND)
}

pub fn phone_call_timeout(tier: &str) -> Duration {
    if tier == TIER_OUTBOUND {
        PHONE_OUTBOUND_TIMEOUT
    } else {
        PHONE_TOOL_TIMEOUT
    }
}

pub fn read_trust_until(res: &PhoneResult) -> Option<Option<TrustUntil>> {
    for c in &res.content {
        if let Ok(v) = JsonValue::parse(&c.text) {
            if let Some(val) = v.get("trust_until") {
                if val.is_null() {
                    return Some(None);
                }
                if let Some(s) = val.as_str() {
                    if let Some(tu) = TrustUntil::parse(s) {
                        return Some(Some(tu));
                    }
                }
            }
        }
    }
    None
}

pub fn handle_phone_link(bridge: Arc<PhoneBridge>, req: &HttpRequest) -> HttpResponse {
    if req.method != "POST" {
        return HttpResponse::json_error(405, "POST only");
    }
    let Ok(body) = JsonValue::parse(&req.body_str()) else {
        return HttpResponse::json_error(400, "invalid JSON");
    };
    let device = body
        .get("device")
        .map(PhoneDevice::from_json)
        .unwrap_or_default();
    let mut tools = Vec::new();
    if let Some(arr) = body.get("tools").and_then(|v| v.as_array()) {
        for item in arr {
            let t = PhoneTool::from_json(item);
            if !valid_tool_name(&t.name) {
                return HttpResponse::json_error(400, &format!("invalid tool name {:?}", t.name));
            }
            if !valid_tier(&t.tier) {
                return HttpResponse::json_error(
                    400,
                    &format!("tool {:?}: tier must be read, act or outbound", t.name),
                );
            }
            tools.push(t);
        }
    }

    let caps = parse_capabilities(&body);
    bridge.set_last_capabilities(caps.clone());

    HttpResponse::sse(move |sink: &mut dyn SseSink, cancel: CancelToken| {
        run_link(
            &bridge,
            device,
            tools,
            caps,
            sink,
            cancel,
            PHONE_PING_INTERVAL,
        );
    })
}

pub fn handle_phone_result(bridge: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    if req.method != "POST" {
        return HttpResponse::json_error(405, "POST only");
    }
    let Ok(val) = JsonValue::parse(&req.body_str()) else {
        return HttpResponse::json_error(400, "invalid JSON");
    };
    let Ok(res) = PhoneResult::from_json(&val) else {
        return HttpResponse::json_error(400, "invalid JSON");
    };
    if res.id.is_empty() {
        return HttpResponse::json_error(400, "id is empty");
    }
    if !bridge.deliver(res) {
        return HttpResponse::json_error(404, "no call waiting for that id");
    }
    HttpResponse::json(200, &JsonValue::empty_object())
}

pub fn first_text_content(res: &PhoneResult) -> String {
    for c in &res.content {
        if (c.kind.is_empty() || c.kind == "text") && !c.text.trim().is_empty() {
            return c.text.trim().to_string();
        }
    }
    String::new()
}

impl PhoneBridge {
    pub fn handle_link(self: &Arc<Self>, req: &HttpRequest) -> HttpResponse {
        handle_phone_link(Arc::clone(self), req)
    }

    pub fn handle_result(&self, req: &HttpRequest) -> HttpResponse {
        handle_phone_result(self, req)
    }

    pub fn handle_status(&self) -> HttpResponse {
        HttpResponse::json(200, &self.status().to_json_value())
    }

    pub fn handle_set_primary(&self, req: &HttpRequest) -> HttpResponse {
        let val = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        let Some(obj) = val.as_object() else {
            return HttpResponse::json_error(400, "invalid JSON object");
        };
        let device_id = obj
            .get_opt_str("device_id")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let Some(device_id) = device_id else {
            return HttpResponse::json_error(400, "device_id is required");
        };
        match self.set_primary(&device_id) {
            Ok(status) => {
                log_act("phone-primary", &device_id);
                HttpResponse::json(200, &status.to_json_value())
            }
            Err(msg) => HttpResponse::json_error(404, &msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_util::LogCapture;

    #[test]
    fn test_capabilities_from_the_link_body() {
        let body =
            JsonValue::parse(r#"{"capabilities":["a2ui","a2ui","Bad Word","","future_thing",7]}"#)
                .unwrap();
        assert_eq!(parse_capabilities(&body), vec!["a2ui", "future_thing"]);
        assert!(parse_capabilities(&JsonValue::parse("{}").unwrap()).is_empty());

        let b = PhoneBridge::new();
        assert!(!b.supports("a2ui"));
        b.set_capabilities(parse_capabilities(&body));
        assert!(b.supports("a2ui"));
        let status = b.status().to_json_value().to_json_string();
        assert!(
            status.contains(r#""capabilities":["a2ui","future_thing"]"#),
            "{status}"
        );
        // An older phone linking replaces the list.
        b.set_capabilities(Vec::new());
        assert!(!b.supports("a2ui"));
        b.note_capability("a2ui");
        b.note_capability("a2ui");
        assert!(b.supports("a2ui"));
        assert_eq!(b.status().capabilities, vec!["a2ui"]);
    }

    /// An SSE sink that fails the first write of `fail_on`.
    struct FailingSink {
        fail_on: &'static str,
        events: Vec<String>,
    }

    impl SseSink for FailingSink {
        fn write_event(&mut self, event: &str, _data: &str) -> std::io::Result<()> {
            if event == self.fail_on {
                return Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "gone"));
            }
            self.events.push(event.to_string());
            Ok(())
        }
    }

    fn sink(fail_on: &'static str) -> FailingSink {
        FailingSink {
            fail_on,
            events: Vec::new(),
        }
    }

    fn device(model: &str) -> PhoneDevice {
        PhoneDevice {
            id: format!("legacy:{}", model),
            name: String::new(),
            model: model.to_string(),
            android: "16".to_string(),
            app_version: String::new(),
        }
    }

    fn device_with_id(id: &str, name: &str, model: &str) -> PhoneDevice {
        PhoneDevice {
            id: id.to_string(),
            name: name.to_string(),
            model: model.to_string(),
            android: "16".to_string(),
            app_version: "0.1.66".to_string(),
        }
    }

    #[test]
    fn device_keeps_the_phone_app_version_and_reports_it() {
        let v = JsonValue::parse(r#"{"model":"Pixel Fold","android":"16","app_version":"0.1.47"}"#)
            .unwrap();
        let dev = PhoneDevice::from_json(&v);
        assert_eq!(dev.app_version, "0.1.47");
        let out = dev.to_json_value();
        assert_eq!(out.get_str("app_version"), "0.1.47");
    }

    #[test]
    fn device_from_an_older_phone_has_no_app_version_field() {
        let v = JsonValue::parse(r#"{"model":"Pixel","android":"15"}"#).unwrap();
        let dev = PhoneDevice::from_json(&v);
        assert_eq!(dev.app_version, "");
        assert!(dev.to_json_value().get("app_version").is_none());
    }

    #[test]
    fn device_app_version_is_bounded_and_printable() {
        let long = format!("0.1.47\n{}", "9".repeat(100));
        let v = JsonValue::parse(&format!(
            r#"{{"model":"Pixel","android":"15","app_version":{:?}}}"#,
            long
        ))
        .unwrap();
        let dev = PhoneDevice::from_json(&v);
        assert_eq!(dev.app_version.len(), 32);
        assert!(dev.app_version.starts_with("0.1.479"));
    }

    /// `2026-11-18T16:50:03Z` and nothing longer: the stamp is to the second.
    fn is_utc_stamp(s: &str) -> bool {
        let b = s.as_bytes();
        s.len() == 20
            && b[4] == b'-'
            && b[7] == b'-'
            && b[10] == b'T'
            && b[13] == b':'
            && b[16] == b':'
            && b[19] == b'Z'
            && s.chars()
                .enumerate()
                .all(|(i, c)| [4, 7, 10, 13, 16, 19].contains(&i) || c.is_ascii_digit())
    }

    fn line_with<'a>(log: &'a str, needle: &str) -> &'a str {
        log.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no log line containing {needle:?} in:\n{log}"))
    }

    #[test]
    fn format_link_duration_reads_as_hours_minutes_seconds() {
        assert_eq!(format_link_duration(Duration::from_secs(0)), "0s");
        assert_eq!(format_link_duration(Duration::from_secs(45)), "45s");
        assert_eq!(format_link_duration(Duration::from_secs(725)), "12m05s");
        assert_eq!(
            format_link_duration(Duration::from_secs(3 * 3600 + 129)),
            "3h02m09s"
        );
    }

    #[test]
    fn utc_stamp_is_rfc3339_to_the_second() {
        let s = utc_stamp();
        assert!(is_utc_stamp(&s), "{s}");
    }

    #[test]
    fn a_link_the_phone_hangs_up_logs_open_and_close_with_time_and_reason() {
        let capture = LogCapture::start();
        let bridge = PhoneBridge::new();
        let cancel = CancelToken::new();
        cancel.cancel(); // the phone has already gone
        let end = run_link(
            &bridge,
            device("Pixel Fold"),
            Vec::new(),
            Vec::new(),
            &mut sink("none"),
            cancel,
            PHONE_PING_INTERVAL,
        );
        assert_eq!(end, LinkEnd::StreamEnded);
        assert!(!bridge.connected());

        let log = capture.contents();
        let open = line_with(&log, "phone link: open");
        assert!(is_utc_stamp(&open[..20]), "{open}");
        assert!(
            open.contains(
                r#"phone link: open id=1 device=legacy:Pixel Fold model="Pixel Fold" tools=0"#
            ),
            "{open}"
        );
        let closed = line_with(&log, "phone link: closed");
        assert!(is_utc_stamp(&closed[..20]), "{closed}");
        assert!(
            closed.ends_with("phone link: closed id=1 reason=stream ended lasted=0s"),
            "{closed}"
        );
    }

    #[test]
    fn a_failed_ping_closes_the_link_and_says_so() {
        let capture = LogCapture::start();
        let bridge = PhoneBridge::new();
        let end = run_link(
            &bridge,
            device("Pixel"),
            Vec::new(),
            Vec::new(),
            &mut sink("ping"),
            CancelToken::new(),
            Duration::from_millis(1),
        );
        assert_eq!(end, LinkEnd::PingFailure);
        assert!(!bridge.connected());
        assert!(
            line_with(&capture.contents(), "phone link: closed").contains("reason=ping failure")
        );
    }

    #[test]
    fn a_failed_call_write_closes_the_link_and_says_so() {
        let capture = LogCapture::start();
        let bridge = Arc::new(PhoneBridge::new());
        let b = Arc::clone(&bridge);
        let caller = std::thread::spawn(move || {
            // Wait for the link, then send it a call it cannot deliver.
            for _ in 0..200 {
                if b.connected() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            b.call("phone.speak", JsonValue::Null, Duration::from_secs(2))
        });
        let end = run_link(
            &bridge,
            device("Pixel"),
            Vec::new(),
            Vec::new(),
            &mut sink("call"),
            CancelToken::new(),
            PHONE_PING_INTERVAL,
        );
        assert_eq!(end, LinkEnd::WriteError);
        let res = caller.join().unwrap().unwrap();
        assert!(
            res.is_error,
            "the waiting call is failed, not left to time out"
        );
        assert!(line_with(&capture.contents(), "phone link: closed").contains("reason=write error"));
    }

    #[test]
    fn a_link_replaced_by_a_newer_one_says_it_was_replaced() {
        let capture = LogCapture::start();
        let bridge = Arc::new(PhoneBridge::new());
        let b = Arc::clone(&bridge);
        let old = std::thread::spawn(move || {
            let mut s = sink("none");
            let log = LogCapture::start();
            let end = run_link(
                &b,
                device_with_id("dev-1", "Daily Phone", "Pixel Fold"),
                Vec::new(),
                Vec::new(),
                &mut s,
                CancelToken::new(),
                PHONE_PING_INTERVAL,
            );
            (end, log.contents())
        });
        for _ in 0..200 {
            if bridge.connected() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // Same device.id reconnects: the new link takes its slot.
        let (_new_id, _dev_id, _rx) = bridge.install(
            device_with_id("dev-1", "Daily Phone", "Pixel Fold"),
            Vec::new(),
            Vec::new(),
            CancelToken::new(),
        );
        let (end, old_log) = old.join().unwrap();
        assert_eq!(end, LinkEnd::Replaced);
        assert!(
            line_with(&old_log, "phone link: closed id=1")
                .contains("reason=replaced by a new link"),
            "{old_log}"
        );
        assert!(bridge.connected(), "the new link stays up");
        drop(capture);
    }

    #[test]
    fn multi_phone_links_do_not_displace_other_devices_and_route_calls_per_device() {
        let bridge = Arc::new(PhoneBridge::new());
        let (_l1, id1, rx1) = bridge.install(
            device_with_id("uuid-1", "Daily Driver", "Pixel Fold"),
            vec![PhoneTool {
                name: "hub.open".to_string(),
                description: "open hub".to_string(),
                input_schema: JsonValue::Null,
                tier: TIER_READ.to_string(),
            }],
            vec!["a2ui".to_string(), "hub".to_string()],
            CancelToken::new(),
        );
        let (_l2, id2, rx2) = bridge.install(
            device_with_id("uuid-2", "Desk Phone", "Pixel 8"),
            vec![PhoneTool {
                name: "hub.open".to_string(),
                description: "open hub".to_string(),
                input_schema: JsonValue::Null,
                tier: TIER_READ.to_string(),
            }],
            vec!["hub".to_string()],
            CancelToken::new(),
        );
        assert_eq!(id1, "uuid-1");
        assert_eq!(id2, "uuid-2");

        let st = bridge.status();
        assert!(st.connected);
        assert_eq!(st.devices.len(), 2);
        assert_eq!(st.devices[0].id, "uuid-1");
        assert_eq!(st.devices[0].name, "Daily Driver");
        assert_eq!(st.devices[1].id, "uuid-2");
        assert_eq!(st.devices[1].name, "Desk Phone");

        // Top-level reflects primary (most recently connected = uuid-2).
        assert_eq!(st.device.as_ref().unwrap().id, "uuid-2");

        // Call targeted at uuid-1 goes only to rx1, never rx2.
        let b_clone = Arc::clone(&bridge);
        let h = std::thread::spawn(move || {
            let call = rx1.recv_timeout(Duration::from_secs(2)).unwrap();
            assert_eq!(call.tool, "hub.open");
            b_clone.deliver(PhoneResult {
                id: call.id,
                content: vec![PhoneContentBlock {
                    kind: "text".to_string(),
                    text: r#"{"shown":true}"#.to_string(),
                }],
                is_error: false,
                trust_until: None,
            });
        });
        let res = bridge
            .call_device(
                "uuid-1",
                "hub.open",
                JsonValue::Null,
                Duration::from_secs(2),
            )
            .unwrap();
        assert!(!res.is_error);
        h.join().unwrap();
        assert!(
            rx2.try_recv().is_err(),
            "uuid-2 should not receive uuid-1 call"
        );

        bridge.set_hub_active("uuid-1", true);
        let st2 = bridge.status();
        assert!(st2.devices[0].hub_active);
        assert!(!st2.devices[1].hub_active);

        // Legacy device without id synthesizes legacy:<model>.
        let legacy = PhoneDevice::from_json(&JsonValue::parse(r#"{"model":"Pixel 7"}"#).unwrap());
        assert_eq!(legacy.id, "legacy:Pixel 7");
    }

    #[test]
    fn test_set_primary_switches_active_device_and_routes_calls() {
        let bridge = Arc::new(PhoneBridge::new());
        let (_id1, _dev1, rx1) = bridge.install(
            PhoneDevice {
                id: "uuid-1".to_string(),
                name: "Pixel Fold".to_string(),
                model: "Pixel Fold".to_string(),
                android: "16".to_string(),
                app_version: "0.1.88".to_string(),
            },
            vec![PhoneTool {
                name: "phone.ping".to_string(),
                description: "ping".to_string(),
                input_schema: JsonValue::Null,
                tier: TIER_ACT.to_string(),
            }],
            vec![],
            CancelToken::new(),
        );
        let (_id2, _dev2, rx2) = bridge.install(
            PhoneDevice {
                id: "uuid-2".to_string(),
                name: "Pixel 9".to_string(),
                model: "Pixel 9".to_string(),
                android: "16".to_string(),
                app_version: "0.1.88".to_string(),
            },
            vec![PhoneTool {
                name: "phone.ping".to_string(),
                description: "ping".to_string(),
                input_schema: JsonValue::Null,
                tier: TIER_ACT.to_string(),
            }],
            vec![],
            CancelToken::new(),
        );

        assert_eq!(bridge.primary_device_id().as_deref(), Some("uuid-2"));

        // Validation errors: missing/empty -> 400; disconnected -> 404.
        assert_eq!(
            bridge
                .handle_set_primary(&HttpRequest::new_test("POST", "/v1/phone/primary", "{}"))
                .status,
            400
        );
        assert_eq!(
            bridge
                .handle_set_primary(&HttpRequest::new_test(
                    "POST",
                    "/v1/phone/primary",
                    r#"{"device_id":"   "}"#,
                ))
                .status,
            400
        );
        assert_eq!(
            bridge
                .handle_set_primary(&HttpRequest::new_test(
                    "POST",
                    "/v1/phone/primary",
                    r#"{"device_id":"missing-id"}"#,
                ))
                .status,
            404
        );

        // Switch primary back to uuid-1 and verify status + routing.
        let resp = bridge.handle_set_primary(&HttpRequest::new_test(
            "POST",
            "/v1/phone/primary",
            r#"{"device_id":"uuid-1"}"#,
        ));
        assert_eq!(resp.status, 200);
        assert_eq!(bridge.primary_device_id().as_deref(), Some("uuid-1"));
        let st = bridge.status();
        assert_eq!(st.device.as_ref().unwrap().id, "uuid-1");

        let b_clone = Arc::clone(&bridge);
        let h = std::thread::spawn(move || {
            let call = rx1.recv_timeout(Duration::from_secs(2)).unwrap();
            assert_eq!(call.tool, "phone.ping");
            b_clone.deliver(PhoneResult {
                id: call.id,
                content: vec![PhoneContentBlock {
                    kind: "text".to_string(),
                    text: r#"{"ok":true}"#.to_string(),
                }],
                is_error: false,
                trust_until: None,
            });
        });
        let res = bridge
            .call("phone.ping", JsonValue::Null, Duration::from_secs(2))
            .unwrap();
        assert!(!res.is_error);
        h.join().unwrap();
        assert!(
            rx2.try_recv().is_err(),
            "uuid-2 must not receive primary call after switching to uuid-1"
        );
    }
}
