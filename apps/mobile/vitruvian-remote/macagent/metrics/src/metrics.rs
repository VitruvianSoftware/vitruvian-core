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

//! macOS system metrics parsers (`top`, `sysctl`, `vm_stat`, `pmset`, `df`, `ioreg`, `netstat`, `route`).

use crate::json::{JsonMap, JsonValue};
use crate::time_util::Timestamp;

/// Payload of `GET /v1/metrics`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub sampled_at: Timestamp,
    pub hostname: String,
    pub uptime_seconds: i64,
    pub cpu: CPU,
    pub memory: Memory,
    pub battery: Battery,
    pub disk: Disk,
    pub network: Network,
    pub thermal: Thermal,
    /// Every figure a client might expect that this agent cannot read without root, with the
    /// reason. Sent so a screen can say "not readable" instead of showing a blank or a zero.
    pub unavailable: std::collections::BTreeMap<String, String>,
}

impl Snapshot {
    pub fn to_json(&self) -> JsonValue {
        self.to_json_value()
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert(
            "sampled_at",
            JsonValue::from_str_val(self.sampled_at.to_rfc3339()),
        );
        m.insert("hostname", JsonValue::from_str_val(&self.hostname));
        m.insert("uptime_seconds", JsonValue::from_i64(self.uptime_seconds));
        m.insert("cpu", self.cpu.to_json_value());
        m.insert("memory", self.memory.to_json_value());
        m.insert("battery", self.battery.to_json_value());
        m.insert("disk", self.disk.to_json_value());
        m.insert("network", self.network.to_json_value());
        m.insert("thermal", self.thermal.to_json_value());
        let mut un = JsonMap::new();
        for (k, v) in &self.unavailable {
            un.insert(k.as_str(), JsonValue::from_str_val(v));
        }
        m.insert("unavailable", JsonValue::Object(un));
        JsonValue::Object(m)
    }

    pub fn to_json_string(&self) -> String {
        self.to_json_value().to_json_string()
    }
}

/// Payload of `GET /v1/host`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Host {
    pub hostname: String,
    pub os_version: String,
    pub build: String,
    pub arch: String,
    pub chip: String,
    pub cores: i32,
    pub memory_bytes: i64,
    pub tailscale_ip: String,
    pub mac_address: String,
    pub wake_on_lan: bool,
}

impl Host {
    pub fn to_json(&self) -> JsonValue {
        self.to_json_value()
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("hostname", JsonValue::from_str_val(&self.hostname));
        m.insert("os_version", JsonValue::from_str_val(&self.os_version));
        m.insert("build", JsonValue::from_str_val(&self.build));
        m.insert("arch", JsonValue::from_str_val(&self.arch));
        m.insert("chip", JsonValue::from_str_val(&self.chip));
        m.insert("cores", JsonValue::from_i32(self.cores));
        m.insert("memory_bytes", JsonValue::from_i64(self.memory_bytes));
        m.insert("tailscale_ip", JsonValue::from_str_val(&self.tailscale_ip));
        if !self.mac_address.is_empty() {
            m.insert("mac_address", JsonValue::from_str_val(&self.mac_address));
        }
        m.insert("wake_on_lan", JsonValue::from_bool(self.wake_on_lan));
        JsonValue::Object(m)
    }

    pub fn to_json_string(&self) -> String {
        self.to_json_value().to_json_string()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CPU {
    pub ready: bool,
    pub user_percent: f64,
    pub sys_percent: f64,
    pub idle_percent: f64,
    pub busy_percent: f64,
    pub load_avg_1: f64,
    pub load_avg_5: f64,
    pub load_avg_15: f64,
}

impl CPU {
    pub fn to_json(&self) -> JsonValue {
        self.to_json_value()
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("ready", JsonValue::from_bool(self.ready));
        m.insert("user_percent", JsonValue::from_f64(self.user_percent));
        m.insert("sys_percent", JsonValue::from_f64(self.sys_percent));
        m.insert("idle_percent", JsonValue::from_f64(self.idle_percent));
        m.insert("busy_percent", JsonValue::from_f64(self.busy_percent));
        m.insert("load_avg_1", JsonValue::from_f64(self.load_avg_1));
        m.insert("load_avg_5", JsonValue::from_f64(self.load_avg_5));
        m.insert("load_avg_15", JsonValue::from_f64(self.load_avg_15));
        // The documented names (API.md, v1.0), which the phone reads. The `load_avg_*` and
        // `sys_percent` spellings above came with the Rust port and are kept so nothing that
        // learned them breaks.
        m.insert("system_percent", JsonValue::from_f64(self.sys_percent));
        m.insert("load_1", JsonValue::from_f64(self.load_avg_1));
        m.insert("load_5", JsonValue::from_f64(self.load_avg_5));
        m.insert("load_15", JsonValue::from_f64(self.load_avg_15));
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Memory {
    pub ready: bool,
    pub total_bytes: i64,
    pub used_bytes: i64,
    pub wired_bytes: i64,
    pub active_bytes: i64,
    pub compressed_bytes: i64,
    pub free_bytes: i64,
    pub swap_used_bytes: i64,
    pub used_percent: f64,
    /// The kernel's own free figure (`kern.memorystatus_level`), the one Activity Monitor's
    /// pressure graph and app memory warnings are based on. Not `100 - used_percent`.
    pub free_percent: i32,
}

impl Memory {
    pub fn to_json(&self) -> JsonValue {
        self.to_json_value()
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("ready", JsonValue::from_bool(self.ready));
        m.insert("total_bytes", JsonValue::from_i64(self.total_bytes));
        m.insert("used_bytes", JsonValue::from_i64(self.used_bytes));
        m.insert("wired_bytes", JsonValue::from_i64(self.wired_bytes));
        m.insert("active_bytes", JsonValue::from_i64(self.active_bytes));
        m.insert(
            "compressed_bytes",
            JsonValue::from_i64(self.compressed_bytes),
        );
        m.insert("free_bytes", JsonValue::from_i64(self.free_bytes));
        m.insert("swap_used_bytes", JsonValue::from_i64(self.swap_used_bytes));
        m.insert("used_percent", JsonValue::from_f64(self.used_percent));
        m.insert("free_percent", JsonValue::from_i32(self.free_percent));
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Battery {
    pub present: bool,
    pub percent: i32,
    pub charging: bool,
    pub on_ac: bool,
    /// "charging", "charged", "AC attached" or "discharging": derived from the flags above.
    pub status: String,
    /// "AC Power" or "Battery Power", in `pmset`'s words.
    pub source: String,
    /// `h:mm`, empty when macOS has no estimate (it reports 65535 minutes on AC).
    pub time_remaining: String,
    pub minutes_remaining: Option<i32>,
    pub temperature_c: Option<f64>,
    pub voltage_mv: i32,
    /// Negative while discharging, zero on AC and not charging.
    pub amperage_ma: i32,
    pub cycle_count: i32,
    /// The battery's own discharge rate, |amperage| x voltage. 0 on AC, which is the truth about
    /// the battery and says nothing about what the Mac draws from the wall.
    pub draw_watts: f64,
    /// What the whole Mac draws from the power adapter (`PowerTelemetryData.SystemPowerIn`).
    pub system_watts: Option<f64>,
}

impl Battery {
    pub fn to_json(&self) -> JsonValue {
        self.to_json_value()
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("present", JsonValue::from_bool(self.present));
        m.insert("percent", JsonValue::from_i32(self.percent));
        m.insert("charging", JsonValue::from_bool(self.charging));
        m.insert("on_ac", JsonValue::from_bool(self.on_ac));
        m.insert("status", JsonValue::from_str_val(&self.status));
        m.insert("source", JsonValue::from_str_val(&self.source));
        if !self.time_remaining.is_empty() {
            m.insert(
                "time_remaining",
                JsonValue::from_str_val(&self.time_remaining),
            );
        }
        match self.temperature_c {
            Some(t) => m.insert("temperature_c", JsonValue::from_f64(t)),
            None => m.insert("temperature_c", JsonValue::Null),
        }
        m.insert(
            "minutes_remaining",
            self.minutes_remaining
                .map_or(JsonValue::Null, JsonValue::from_i32),
        );
        m.insert("voltage_mv", JsonValue::from_i32(self.voltage_mv));
        m.insert("amperage_ma", JsonValue::from_i32(self.amperage_ma));
        m.insert("cycle_count", JsonValue::from_i32(self.cycle_count));
        m.insert("draw_watts", JsonValue::from_f64(self.draw_watts));
        m.insert(
            "system_watts",
            self.system_watts
                .map_or(JsonValue::Null, JsonValue::from_f64),
        );
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Disk {
    pub ready: bool,
    pub mount: String,
    pub total_bytes: i64,
    pub used_bytes: i64,
    pub avail_bytes: i64,
    pub used_percent: f64,
}

impl Disk {
    pub fn to_json(&self) -> JsonValue {
        self.to_json_value()
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("ready", JsonValue::from_bool(self.ready));
        m.insert("mount", JsonValue::from_str_val(&self.mount));
        m.insert("total_bytes", JsonValue::from_i64(self.total_bytes));
        m.insert("used_bytes", JsonValue::from_i64(self.used_bytes));
        m.insert("avail_bytes", JsonValue::from_i64(self.avail_bytes));
        m.insert("available_bytes", JsonValue::from_i64(self.avail_bytes));
        m.insert("used_percent", JsonValue::from_f64(self.used_percent));
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Network {
    pub ready: bool,
    pub interface: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
}

impl Network {
    pub fn to_json(&self) -> JsonValue {
        self.to_json_value()
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("ready", JsonValue::from_bool(self.ready));
        m.insert("interface", JsonValue::from_str_val(&self.interface));
        m.insert("rx_bytes", JsonValue::from_u64(self.rx_bytes));
        m.insert("tx_bytes", JsonValue::from_u64(self.tx_bytes));
        m.insert(
            "rx_bytes_per_sec",
            JsonValue::from_f64(self.rx_bytes_per_sec),
        );
        m.insert(
            "tx_bytes_per_sec",
            JsonValue::from_f64(self.tx_bytes_per_sec),
        );
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Thermal {
    pub ready: bool,
    pub pressure: String,
    /// True when `pmset` reports a CPU speed limit below 100%.
    pub throttled: bool,
    /// 100 when not throttling: `pmset` only prints the key while a limit is in effect.
    pub cpu_speed_limit_percent: i32,
}

impl Default for Thermal {
    /// Not read yet: no pressure, and no limit (100%), so a failed `pmset` never reads as throttled.
    fn default() -> Self {
        Thermal {
            ready: false,
            pressure: String::new(),
            throttled: false,
            cpu_speed_limit_percent: 100,
        }
    }
}

impl Thermal {
    pub fn to_json(&self) -> JsonValue {
        self.to_json_value()
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut m = JsonMap::new();
        m.insert("ready", JsonValue::from_bool(self.ready));
        m.insert("pressure", JsonValue::from_str_val(&self.pressure));
        m.insert("throttled", JsonValue::from_bool(self.throttled));
        m.insert(
            "cpu_speed_limit_percent",
            JsonValue::from_i32(self.cpu_speed_limit_percent),
        );
        JsonValue::Object(m)
    }
}

/// One reading of the kernel's CPU tick counters (macOS `host_cpu_load_info`):
/// how many clock ticks every core together has spent in each state since boot.
/// The kernel keeps them as 32-bit `natural_t`, so they wrap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTicks {
    pub user: u32,
    pub system: u32,
    pub idle: u32,
    pub nice: u32,
}

/// Turns two successive [`CpuTicks`] readings into the `(user, sys, idle)`
/// percentages `top` prints on its `CPU usage:` line, rounded to two places
/// as `top` prints them, so the wire values keep the same shape.
///
/// Like `top`, niced user time counts as user. Each counter is differenced
/// with wrapping arithmetic, so one 32-bit wrap between readings is handled.
/// Returns `None` when no ticks elapsed (the same reading twice), because
/// there is no honest percentage to report for an empty window.
pub fn cpu_percent_from_ticks(prev: CpuTicks, cur: CpuTicks) -> Option<(f64, f64, f64)> {
    let user =
        u64::from(cur.user.wrapping_sub(prev.user)) + u64::from(cur.nice.wrapping_sub(prev.nice));
    let sys = u64::from(cur.system.wrapping_sub(prev.system));
    let idle = u64::from(cur.idle.wrapping_sub(prev.idle));
    let total = user + sys + idle;
    if total == 0 {
        return None;
    }
    let pct = |n: u64| ((n as f64) * 10_000.0 / (total as f64)).round() / 100.0;
    Some((pct(user), pct(sys), pct(idle)))
}

/// Parses `{ 2.41 2.18 1.97 }` (or bare `2.41 2.18 1.97`) from `sysctl -n vm.loadavg`.
pub fn parse_load_avg(out: &str) -> Option<(f64, f64, f64)> {
    let cleaned = out.replace(['{', '}'], " ");
    let nums: Vec<f64> = cleaned
        .split_whitespace()
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    if nums.len() >= 3 {
        Some((nums[0], nums[1], nums[2]))
    } else {
        None
    }
}

/// Parses `vm_stat` output and combines it with `hw.memsize` (`total_bytes`).
pub fn parse_vm_stat(out: &str, total_bytes: i64) -> Memory {
    let mut page_size: i64 = 16384;
    for line in out.lines() {
        if let Some(idx) = line.find("page size of ") {
            let after = &line[idx + "page size of ".len()..];
            if let Some(end) = after.find(" bytes") {
                if let Ok(ps) = after[..end].trim().parse::<i64>() {
                    if ps > 0 {
                        page_size = ps;
                        break;
                    }
                }
            }
        }
    }

    let mut pages = std::collections::HashMap::new();
    for line in out.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val_str = v.trim().trim_end_matches('.');
            if let Ok(n) = val_str.parse::<i64>() {
                pages.insert(key, n);
            }
        }
    }

    if pages.is_empty() {
        return Memory::default();
    }

    let active = pages.get("Pages active").copied().unwrap_or(0) * page_size;
    let wired = pages.get("Pages wired down").copied().unwrap_or(0) * page_size;
    let compressed = pages
        .get("Pages occupied by compressor")
        .copied()
        .unwrap_or(0)
        * page_size;
    let free = pages.get("Pages free").copied().unwrap_or(0) * page_size;
    let inactive = pages.get("Pages inactive").copied().unwrap_or(0) * page_size;
    let speculative = pages.get("Pages speculative").copied().unwrap_or(0) * page_size;

    let used = active + wired + compressed;
    let mut m = Memory {
        ready: true,
        total_bytes,
        used_bytes: used,
        wired_bytes: wired,
        active_bytes: active,
        compressed_bytes: compressed,
        free_bytes: free + inactive + speculative,
        swap_used_bytes: 0,
        used_percent: 0.0,
        free_percent: 0,
    };
    if total_bytes > 0 {
        m.free_bytes = (total_bytes - used).max(0);
        m.used_percent = (used as f64 / total_bytes as f64) * 100.0;
    }
    m
}

/// What `AppleSmartBattery` reports for `TimeRemaining` when it has no estimate (on AC, and for a
/// while after any change).
const UNKNOWN_MINUTES: i32 = 65535;

/// Parses `ioreg -r -c AppleSmartBattery -d 1`, which is what the sampler runs.
///
/// The registry prints `"Key" = Value`, one per line. The units are the trap: `Voltage` is
/// millivolts, `Amperage` milliamps and signed, `TimeRemaining` minutes with 65535 meaning
/// unknown. No `CurrentCapacity` at all means a Mac without a battery (mini, Studio), which is
/// not an error.
///
/// This used to parse `pmset -g batt` output while the sampler handed it `ioreg` output, so every
/// MacBook reported "no battery".
pub fn parse_battery(out: &str) -> Battery {
    let mut kv: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    for line in out.lines() {
        let line = line.trim();
        if !line.starts_with('"') {
            continue;
        }
        if let Some((k, v)) = line.split_once(" = ") {
            kv.entry(k.trim_matches('"')).or_insert(v.trim());
        }
    }
    let Some(current) = kv
        .get("CurrentCapacity")
        .and_then(|v| v.parse::<i32>().ok())
    else {
        return Battery::default();
    };
    let num = |k: &str| kv.get(k).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
    let yes = |k: &str| kv.get(k).is_some_and(|v| *v == "Yes");

    let mut b = Battery {
        present: true,
        percent: current,
        charging: yes("IsCharging"),
        on_ac: yes("ExternalConnected"),
        voltage_mv: num("Voltage"),
        amperage_ma: num("Amperage"),
        cycle_count: num("CycleCount"),
        ..Battery::default()
    };
    // MaxCapacity is 100 on Apple Silicon (CurrentCapacity is already a percentage) but a raw mAh
    // figure on some Intel models.
    let max = num("MaxCapacity");
    if max > 0 && max != 100 {
        b.percent = current * 100 / max;
    }
    if let Some(t) = kv.get("Temperature").and_then(|v| v.parse::<i64>().ok()) {
        if t > 0 {
            b.temperature_c = Some(t as f64 / 100.0);
        }
    }
    if let Some(telemetry) = kv.get("PowerTelemetryData") {
        if let Some(idx) = telemetry.find("\"SystemPowerIn\"=") {
            let rest = &telemetry[idx + "\"SystemPowerIn\"=".len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(mw) = digits.parse::<i64>() {
                if mw > 0 {
                    b.system_watts = Some(mw as f64 / 1000.0);
                }
            }
        }
    }
    if b.amperage_ma < 0 {
        b.draw_watts = f64::from(-b.amperage_ma) * f64::from(b.voltage_mv) / 1e6;
    }
    if kv.contains_key("TimeRemaining") {
        let tr = num("TimeRemaining");
        if tr != UNKNOWN_MINUTES && tr > 0 {
            b.minutes_remaining = Some(tr);
            b.time_remaining = format!("{}:{:02}", tr / 60, tr % 60);
        }
    }
    b.source = if b.on_ac { "AC Power" } else { "Battery Power" }.to_string();
    b.status = if b.charging {
        "charging"
    } else if b.on_ac && yes("FullyCharged") {
        "charged"
    } else if b.on_ac {
        "AC attached"
    } else {
        "discharging"
    }
    .to_string();
    b
}

/// Parses `sysctl -n vm.swapusage`: `total = 9216.00M  used = 7894.38M  free = 1321.62M  (encrypted)`.
/// Returns the bytes in use. Readable without root.
pub fn parse_swapusage(out: &str) -> Option<i64> {
    let idx = out.find("used = ")?;
    let rest = &out[idx + "used = ".len()..];
    let token = rest.split_whitespace().next()?;
    let (num, unit) = token.split_at(
        token
            .find(|c: char| c.is_ascii_alphabetic())
            .unwrap_or(token.len()),
    );
    let n: f64 = num.parse().ok()?;
    let mult = match unit.to_ascii_uppercase().as_str() {
        "" | "B" => 1.0,
        "K" => 1024.0,
        "M" => 1024.0 * 1024.0,
        "G" => 1024.0 * 1024.0 * 1024.0,
        "T" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * mult).round() as i64)
}

/// Parses `df -k /`.
pub fn parse_df(out: &str) -> Disk {
    let lines: Vec<&str> = out.trim().lines().collect();
    if lines.len() < 2 {
        return Disk::default();
    }
    let fields: Vec<&str> = lines[1].split_whitespace().collect();
    if fields.len() < 6 {
        return Disk::default();
    }
    let total_kb = match fields[1].parse::<i64>() {
        Ok(v) if v > 0 => v,
        _ => return Disk::default(),
    };
    let used_kb = match fields[2].parse::<i64>() {
        Ok(v) => v,
        Err(_) => return Disk::default(),
    };
    let avail_kb = match fields[3].parse::<i64>() {
        Ok(v) => v,
        Err(_) => return Disk::default(),
    };
    let mount = fields[fields.len() - 1].to_string();
    let total = total_kb * 1024;
    let used = used_kb * 1024;
    let avail = avail_kb * 1024;
    let mut pct = 0.0;
    if used + avail > 0 {
        pct = (used as f64 / (used + avail) as f64) * 100.0;
    }
    Disk {
        ready: true,
        mount,
        total_bytes: total,
        used_bytes: used,
        avail_bytes: avail,
        used_percent: pct,
    }
}

/// Parses `ioreg -rn AppleSmartBattery` for centi-degrees Celsius battery temperature.
pub fn parse_nested_battery_temperature(out: &str) -> Option<f64> {
    let stripped = without_commands(out);
    for line in stripped.lines() {
        if let Some(idx) = line.find("\"Temperature\"") {
            let after = &line[idx + "\"Temperature\"".len()..];
            let after = after.trim_start();
            if let Some(after_eq) = after.strip_prefix('=') {
                let after_eq = after_eq.trim_start();
                let digits_len = after_eq.bytes().take_while(|b| b.is_ascii_digit()).count();
                if digits_len > 0 {
                    if let Ok(raw) = after_eq[..digits_len].parse::<i64>() {
                        if (1000..=4000).contains(&raw) {
                            return Some((raw as f64) / 100.0);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Strips `"Commands" = { ... }` sub-dictionaries from `ioreg` output so nested
/// `"Temperature"` keys inside `"Commands"` are not mistaken for battery temperature.
pub fn without_commands(out: &str) -> String {
    let Some(i) = out.find("\"Commands\"") else {
        return out.to_string();
    };
    let after = &out[i..];
    let Some(rel_open) = after.find('{') else {
        return out.to_string();
    };
    let open = i + rel_open;
    let mut depth = 0i32;
    for (offset, ch) in out[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let end = open + offset + 1;
                    let mut result = String::with_capacity(out.len() - (end - i));
                    result.push_str(&out[..i]);
                    result.push_str(&out[end..]);
                    return result;
                }
            }
            _ => {}
        }
    }
    out.to_string()
}

/// Extracts `(rx_bytes, tx_bytes)` for `iface` from `netstat -ibn`.
pub fn parse_netstat(out: &str, iface: &str) -> Option<(u64, u64)> {
    if iface.is_empty() {
        return None;
    }
    for line in out.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 || fields[0] != iface {
            continue;
        }
        if !fields[2].starts_with("<Link#") {
            continue;
        }
        if let (Ok(rx), Ok(tx)) = (fields[6].parse::<u64>(), fields[9].parse::<u64>()) {
            return Some((rx, tx));
        }
    }
    None
}

/// Extracts the interface name from `route -n get default`.
pub fn parse_default_interface(out: &str) -> String {
    for line in out.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("interface:") {
            let token = rest.split_whitespace().next().unwrap_or("");
            if !token.is_empty() {
                return token.to_string();
            }
        }
    }
    String::new()
}

/// Parses `pmset -g therm`.
pub fn parse_therm(out: &str) -> Thermal {
    let limit = cpu_speed_limit(out);
    let mut t = parse_therm_pressure(out);
    t.cpu_speed_limit_percent = limit;
    t.throttled = limit < 100;
    t
}

/// `CPU_Speed_Limit = <N>` from `pmset -g therm`; 100 when absent, because `pmset` only prints it
/// while a limit is in effect.
fn cpu_speed_limit(out: &str) -> i32 {
    for line in out.lines() {
        if let Some((k, v)) = line.split_once('=') {
            if k.trim().eq_ignore_ascii_case("cpu_speed_limit") {
                if let Ok(n) = v.trim().parse::<i32>() {
                    return n;
                }
            }
        }
    }
    100
}

fn parse_therm_pressure(out: &str) -> Thermal {
    let lower = out.to_ascii_lowercase();
    if lower.contains("no thermal warning level has been recorded")
        && lower.contains("no performance warning level has been recorded")
    {
        return Thermal {
            ready: true,
            pressure: "nominal".to_string(),
            ..Thermal::default()
        };
    }

    // CPU_Scheduler_Limit / CPU_Speed_Limit = <N>: the tighter of the two decides. Taking the
    // first one found read a 72% speed limit as nominal whenever the scheduler limit, which
    // `pmset` prints first, was still 100.
    let mut tightest: Option<i32> = None;
    for line in out.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            if k.eq_ignore_ascii_case("cpu_scheduler_limit")
                || k.eq_ignore_ascii_case("cpu_speed_limit")
            {
                if let Ok(lim) = v.trim().parse::<i32>() {
                    tightest = Some(tightest.map_or(lim, |t| t.min(lim)));
                }
            }
        }
    }
    if let Some(lim) = tightest {
        let pressure = if lim <= 50 {
            "critical"
        } else if lim < 100 {
            "serious"
        } else {
            "nominal"
        };
        return Thermal {
            ready: true,
            pressure: pressure.to_string(),
            ..Thermal::default()
        };
    }

    // Check thermal warning level: <word>
    if let Some(idx) = lower.find("thermal warning level") {
        let after = lower[idx + "thermal warning level".len()..].trim_start();
        let after = after
            .strip_prefix(':')
            .or_else(|| after.strip_prefix('='))
            .unwrap_or(after)
            .trim_start();
        let lvl: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if lvl.contains("critical") || lvl.contains("sleeping") {
            return Thermal {
                ready: true,
                pressure: "critical".to_string(),
                ..Thermal::default()
            };
        }
        if lvl.contains("moderate") || lvl.contains("heavy") || lvl.contains("serious") {
            return Thermal {
                ready: true,
                pressure: "serious".to_string(),
                ..Thermal::default()
            };
        }
        if lvl.contains("nominal") || lvl.contains("normal") || lvl == "0" {
            return Thermal {
                ready: true,
                pressure: "nominal".to_string(),
                ..Thermal::default()
            };
        }
    }

    Thermal {
        ready: false,
        pressure: "unknown".to_string(),
        ..Thermal::default()
    }
}

/// Parses `{ sec = 1757180000, usec = 123456 } ...` from `sysctl -n kern.boottime`.
pub fn parse_boottime(out: &str, now: Timestamp) -> Option<i64> {
    let idx = out.find("sec =")?;
    let after = out[idx + "sec =".len()..].trim_start();
    let digits_len = after.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len == 0 {
        return None;
    }
    let sec = after[..digits_len].parse::<i64>().ok()?;
    let now_sec = now.unix_secs();
    if sec <= 0 || now_sec < sec {
        return None;
    }
    Some(now_sec - sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks(user: u32, system: u32, idle: u32, nice: u32) -> CpuTicks {
        CpuTicks {
            user,
            system,
            idle,
            nice,
        }
    }

    #[test]
    fn cpu_percent_from_ticks_all_idle() {
        let prev = ticks(1_000, 500, 10_000, 0);
        let cur = ticks(1_000, 500, 10_400, 0);
        assert_eq!(cpu_percent_from_ticks(prev, cur), Some((0.0, 0.0, 100.0)));
    }

    #[test]
    fn cpu_percent_from_ticks_busy() {
        // 300 user + 100 nice + 200 sys + 400 idle = 1000 ticks.
        let prev = ticks(1_000, 500, 10_000, 50);
        let cur = ticks(1_300, 700, 10_400, 150);
        assert_eq!(cpu_percent_from_ticks(prev, cur), Some((40.0, 20.0, 40.0)));
    }

    #[test]
    fn cpu_percent_from_ticks_rounds_to_two_places_like_top() {
        // 1/3 each: top prints 33.33%.
        let prev = ticks(0, 0, 0, 0);
        let cur = ticks(1, 1, 1, 0);
        assert_eq!(
            cpu_percent_from_ticks(prev, cur),
            Some((33.33, 33.33, 33.33))
        );
    }

    #[test]
    fn cpu_percent_from_ticks_survives_counter_wrap() {
        // user wraps from near u32::MAX past zero: 10 + 90 = 100 ticks elapsed.
        let prev = ticks(u32::MAX - 9, 0, 0, 0);
        let cur = ticks(90, 0, 300, 0);
        assert_eq!(cpu_percent_from_ticks(prev, cur), Some((25.0, 0.0, 75.0)));
    }

    #[test]
    fn cpu_percent_from_ticks_zero_delta_is_none() {
        let t = ticks(1_000, 500, 10_000, 7);
        assert_eq!(cpu_percent_from_ticks(t, t), None);
    }

    #[test]
    fn cpu_percent_from_ticks_first_sample_from_boot() {
        // A first reading against an all-zero baseline is the since-boot average.
        let cur = ticks(2_000, 1_000, 7_000, 0);
        assert_eq!(
            cpu_percent_from_ticks(CpuTicks::default(), cur),
            Some((20.0, 10.0, 70.0))
        );
    }

    #[test]
    fn test_parse_load_avg() {
        for inp in ["{ 2.41 2.18 1.97 }\n", "2.41 2.18 1.97\n"] {
            let (l1, l5, l15) = parse_load_avg(inp).expect("parse_load_avg failed");
            assert_eq!((l1, l5, l15), (2.41, 2.18, 1.97));
        }
    }

    #[test]
    fn test_parse_vm_stat() {
        let sample = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\n\
Pages free:                              120000.\n\
Pages active:                            410000.\n\
Pages inactive:                          390000.\n\
Pages speculative:                         8000.\n\
Pages throttled:                              0.\n\
Pages wired down:                        180000.\n\
Pages purgeable:                          12000.\n\
\"Translation faults\":                 912834912.\n\
Pages copy-on-write:                   41293841.\n\
Pages zero filled:                    512938412.\n\
Pages reactivated:                      8123941.\n\
Pages purged:                           2193841.\n\
File-backed pages:                       310000.\n\
Anonymous pages:                         498000.\n\
Pages stored in compressor:              220000.\n\
Pages occupied by compressor:             90000.\n";
        let total = 32i64 * 1024 * 1024 * 1024;
        let m = parse_vm_stat(sample, total);
        assert!(m.ready);
        let want_used = (410000i64 + 180000 + 90000) * 16384;
        assert_eq!(m.used_bytes, want_used);
        assert_eq!(m.used_bytes + m.free_bytes, total);
        assert!(m.used_percent > 30.0 && m.used_percent < 36.0);
    }

    /// Trimmed from `ioreg -r -c AppleSmartBattery -d 1` on a MacBook Pro (macOS 27.3) on AC.
    const IOREG_ON_AC: &str = "+-o AppleSmartBattery  <class AppleSmartBattery, id 0x100000a1f>\n\
    {\n\
      \"TimeRemaining\" = 65535\n\
      \"ExternalConnected\" = Yes\n\
      \"Voltage\" = 12590\n\
      \"MaxCapacity\" = 100\n\
      \"CurrentCapacity\" = 95\n\
      \"PowerTelemetryData\" = {\"SystemLoad\"=32140,\"SystemPowerIn\"=32140,\"SystemVoltageIn\"=20000}\n\
      \"CycleCount\" = 36\n\
      \"FullyCharged\" = No\n\
      \"Amperage\" = 0\n\
      \"IsCharging\" = No\n\
    }\n";

    #[test]
    fn test_parse_battery_ioreg_on_ac() {
        let b = parse_battery(IOREG_ON_AC);
        assert!(b.present, "a MacBook's ioreg output must read as a battery");
        assert_eq!(b.percent, 95);
        assert!(b.on_ac);
        assert!(!b.charging);
        assert_eq!(b.status, "AC attached");
        assert_eq!(b.source, "AC Power");
        assert_eq!(b.cycle_count, 36);
        assert_eq!(b.draw_watts, 0.0, "the battery draws nothing on AC");
        assert_eq!(b.system_watts, Some(32.14));
        assert_eq!(b.minutes_remaining, None, "65535 means no estimate");
        assert_eq!(b.time_remaining, "");
    }

    #[test]
    fn test_parse_battery_ioreg_discharging() {
        let sample = "    {\n\
      \"TimeRemaining\" = 252\n\
      \"ExternalConnected\" = No\n\
      \"Voltage\" = 12000\n\
      \"MaxCapacity\" = 100\n\
      \"CurrentCapacity\" = 78\n\
      \"Amperage\" = -1500\n\
      \"IsCharging\" = No\n\
      \"Temperature\" = 3048\n\
    }\n";
        let b = parse_battery(sample);
        assert!(b.present);
        assert_eq!(b.percent, 78);
        assert!(!b.on_ac);
        assert_eq!(b.status, "discharging");
        assert_eq!(b.source, "Battery Power");
        assert!((b.draw_watts - 18.0).abs() < 1e-9);
        assert_eq!(b.minutes_remaining, Some(252));
        assert_eq!(b.time_remaining, "4:12");
        assert_eq!(b.temperature_c, Some(30.48));
        assert_eq!(b.system_watts, None);
    }

    #[test]
    fn test_parse_battery_intel_raw_capacity() {
        let sample = "  \"MaxCapacity\" = 5000\n  \"CurrentCapacity\" = 2500\n  \"ExternalConnected\" = Yes\n  \"IsCharging\" = Yes\n";
        let b = parse_battery(sample);
        assert_eq!(b.percent, 50);
        assert_eq!(b.status, "charging");
    }

    #[test]
    fn test_parse_battery_desktop_mac_no_battery() {
        // A Mac mini prints nothing for the class at all.
        assert!(!parse_battery("").present);
        assert!(!parse_battery("Now drawing from 'AC Power'\n").present);
    }

    #[test]
    fn test_parse_swapusage() {
        assert_eq!(
            parse_swapusage("total = 9216.00M  used = 7894.38M  free = 1321.62M  (encrypted)\n"),
            Some((7894.38f64 * 1024.0 * 1024.0).round() as i64)
        );
        assert_eq!(
            parse_swapusage("total = 0.00M  used = 0.00M  free = 0.00M  (encrypted)"),
            Some(0)
        );
        assert_eq!(parse_swapusage("vm.swapusage: unknown"), None);
    }

    #[test]
    fn test_parse_therm_speed_limit() {
        let idle = parse_therm(
            "Note: No thermal warning level has been recorded\nNote: No performance warning level has been recorded\n",
        );
        assert!(!idle.throttled);
        assert_eq!(idle.cpu_speed_limit_percent, 100);
        let hot = parse_therm("\tCPU_Scheduler_Limit \t= 100\n\tCPU_Speed_Limit \t= 72\n");
        assert!(hot.throttled);
        assert_eq!(hot.cpu_speed_limit_percent, 72);
        assert_eq!(hot.pressure, "serious");
        assert!(
            !Thermal::default().throttled,
            "an unread pmset must not look throttled"
        );
    }

    #[test]
    fn test_parse_nested_battery_temperature() {
        let sample = "+-o AppleSmartBattery  <class AppleSmartBattery>\n\
    {\n\
      \"Commands\" = {\"Temperature\"=0,\"Flags\"=5}\n\
      \"VirtualTemperature\" = 2948\n\
      \"Temperature\" = 3015\n\
    }\n";
        let t = parse_nested_battery_temperature(sample).expect("temperature should parse");
        assert!((t - 30.15).abs() < 0.001);
    }

    #[test]
    fn test_parse_df() {
        let sample = "Filesystem   1024-blocks      Used Available Capacity iused ifree %iused  Mounted on\n\
/dev/disk3s1s1 971350180 412398120 541203940    44%  412398 5412039400    0%   /\n";
        let d = parse_df(sample);
        assert!(d.ready);
        assert_eq!(d.mount, "/");
        assert_eq!(d.total_bytes, 971350180i64 * 1024);
        assert!(d.used_percent >= 43.0 && d.used_percent <= 44.0);
    }

    #[test]
    fn test_parse_netstat() {
        let sample = "Name       Mtu   Network       Address            Ipkts Ierrs     Ibytes    Opkts Oerrs     Obytes  Coll\n\
lo0        16384 <Link#1>                        192831     0   48192831   192831     0   48192831     0\n\
lo0        16384 127           127.0.0.1         192831     -   48192831   192831     -   48192831     -\n\
en0        1500  <Link#14>     a4:cf:99:12:34:56 9812734     0 8912734912  4129834     0 1293847123     0\n\
en0        1500  192.168.1     192.168.1.42     9812734     - 8912734912  4129834     - 1293847123     -\n";
        let (rx, tx) = parse_netstat(sample, "en0").expect("parse_netstat failed");
        assert_eq!(rx, 8912734912);
        assert_eq!(tx, 1293847123);
    }

    #[test]
    fn test_parse_default_interface() {
        let sample = "   route to: default\n\
destination: default\n\
       mask: default\n\
    gateway: 192.168.1.1\n\
  interface: en0\n\
      flags: <UP,GATEWAY,DONE,STATIC,PRCLONING,GLOBAL>\n";
        assert_eq!(parse_default_interface(sample), "en0");
    }

    #[test]
    fn test_parse_therm() {
        let cases = [
            (
                "Note: No thermal warning level has been recorded\nNote: No performance warning level has been recorded\n",
                "nominal",
                true,
            ),
            (
                "t = 0.00\n\tCPU_Scheduler_Limit \t= 100\n\tCPU_Available_CPUs \t= 12\n\tCPU_Speed_Limit \t= 100\n",
                "nominal",
                true,
            ),
            ("\tCPU_Speed_Limit \t= 72\n", "serious", true),
            ("\tCPU_Speed_Limit \t= 40\n", "critical", true),
            ("", "unknown", false),
        ];
        for (inp, want_p, want_ok) in cases {
            let th = parse_therm(inp);
            assert_eq!(th.ready, want_ok, "input {:?}", inp);
            assert_eq!(th.pressure, want_p, "input {:?}", inp);
        }
    }

    #[test]
    fn test_parse_boottime() {
        let now = Timestamp::from_unix_secs(1757200000);
        let sample = "{ sec = 1757180000, usec = 412893 } Sun Sep  6 19:13:20 2026\n";
        let up = parse_boottime(sample, now).expect("parse_boottime failed");
        assert_eq!(up, 20000);
    }
}
