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

//! Freefall's `providers/gemini_computer_use.py`: a Gemini Computer Use
//! model (default `gemini-4-neon`) called with the native `computerUse` tool
//! for `ENVIRONMENT_DESKTOP`.
//!
//! The model answers with function calls (`click_at`, `type_text_at`, ...)
//! whose points are on a 0-999 grid. Each call becomes Freefall command
//! lines with the points already in screenshot pixels, so this provider's
//! coordinate space is "pixels". Lines go out as each call arrives.
//!
//! An unknown or unsupported action, and a blocked or unconfirmed safety
//! decision, becomes a `say "..."` line: nothing is dropped silently.
//!
//! Not ported: Python's `StreamTiming` (header, first-token and done times,
//! the usage token counts), which the Rust planner does not keep.

use std::sync::Mutex;

use freefall_lines::commands::{MAX_TYPE_CHARS, MAX_WAIT_MS};
use freefall_lines::keys::normalize_key;
use freefall_pycompat::text::{lower, repr, round, squash, strip};
use serde_json::{Map, Value, json};

use super::http::{Http, failure_text, sse_json};
use crate::frame::Frame;
use crate::planner::{Message, ModelCall};

pub const DEFAULT_MODEL: &str = "gemini-4-neon";
pub const DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";
pub const DEFAULT_ENVIRONMENT: &str = "ENVIRONMENT_DESKTOP";
/// The model's grid: points run 0-999 on each axis.
const GRID_SIZE: f64 = 1000.0;
pub const DEFAULT_SCROLL_MAGNITUDE: i64 = 300;
/// The screenshot size assumed when a turn carries no image.
pub const DEFAULT_WIDTH: u32 = 1280;
pub const DEFAULT_HEIGHT: u32 = 800;

/// Extra key names Gemini Computer Use sends (X11, Playwright and W3C
/// names), mapped to canonical `freefall.act.keys` names.
const GEMINI_KEY_ALIASES: &[(&str, &str)] = &[
    ("control_l", "control"),
    ("control_r", "rightcontrol"),
    ("ctrl_l", "control"),
    ("ctrl_r", "rightcontrol"),
    ("shift_l", "shift"),
    ("shift_r", "rightshift"),
    ("alt_l", "option"),
    ("alt_r", "rightoption"),
    ("option_l", "option"),
    ("option_r", "rightoption"),
    ("super_l", "cmd"),
    ("super_r", "rightcmd"),
    ("meta_l", "cmd"),
    ("meta_r", "rightcmd"),
    ("command_l", "cmd"),
    ("command_r", "rightcmd"),
    ("caps_lock", "capslock"),
    ("arrow_left", "left"),
    ("arrow_right", "right"),
    ("arrow_up", "up"),
    ("arrow_down", "down"),
    ("kp_enter", "return"),
    ("linefeed", "return"),
    ("prior", "pageup"),
    ("next", "pagedown"),
    ("bracketleft", "["),
    ("bracketright", "]"),
    ("apostrophe", "'"),
    ("grave", "`"),
    ("audio_raise_volume", "volumeup"),
    ("audio_lower_volume", "volumedown"),
    ("audio_mute", "mute"),
];

// ── Python value helpers ─────────────────────────────────────────────────

/// `repr(x)` of a JSON value as Python prints what json.loads made.
fn py_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if !(n.is_i64() || n.is_u64()) => crate::pyjson::py_float(f),
            _ => n.to_string(),
        },
        Value::String(s) => repr(s),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(py_repr).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(k, v)| format!("{}: {}", repr(k), py_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// `str(x)` of a JSON value.
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => py_repr(other),
    }
}

/// Python truthiness of a JSON value.
fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => false,
        Value::Bool(true) => true,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(is_truthy)
}

/// A finite int or float (never a bool): what `isinstance(v, (int, float))
/// and math.isfinite(v)` accepts.
fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        _ => None,
    }
}

// ── Line building ────────────────────────────────────────────────────────

/// `quote_arg`: text as one double-quoted, single-line command argument.
pub fn quote_arg(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\\n")
        .replace('\t', "\\t");
    format!("\"{escaped}\"")
}

/// `format_say`: a `say` line, whitespace squashed ("action noted" when
/// nothing is left).
pub fn format_say(text: &str) -> String {
    let cleaned = squash(text);
    let cleaned = if cleaned.is_empty() {
        "action noted"
    } else {
        cleaned.as_str()
    };
    format!("say {}", quote_arg(cleaned))
}

/// `denormalize_coord`: a 0-999 grid coordinate as a pixel in
/// `[0, size - 1]`.
pub fn denormalize_coord(value: &Value, size: i64) -> Result<i64, String> {
    if size <= 0 {
        return Err(format!("screenshot dimension must be positive, got {size}"));
    }
    let Some(v) = number(value) else {
        return Err(format!("invalid coordinate: {}", py_repr(value)));
    };
    let clamped = v.min(GRID_SIZE - 1.0).max(0.0);
    // `int()` truncates; the value is never negative here.
    let px = ((clamped / GRID_SIZE) * size as f64) as i64;
    Ok(px.clamp(0, size - 1))
}

/// `denormalize_point`: an `(x, y)` pair on the grid as screenshot pixels.
pub fn denormalize_point(
    x: &Value,
    y: &Value,
    width: i64,
    height: i64,
) -> Result<(i64, i64), String> {
    Ok((denormalize_coord(x, width)?, denormalize_coord(y, height)?))
}

/// `denormalize_magnitude`: a 0-999 scroll magnitude as a positive pixel
/// distance along an axis (halves round to even, as Python's `round`).
pub fn denormalize_magnitude(magnitude: &Value, axis_size: i64) -> Result<i64, String> {
    if axis_size <= 0 {
        return Err(format!("axis dimension must be positive, got {axis_size}"));
    }
    let Some(m) = number(magnitude) else {
        return Err(format!("invalid scroll magnitude: {}", py_repr(magnitude)));
    };
    let clamped = m.abs().min(GRID_SIZE).max(0.0);
    Ok(round((clamped / GRID_SIZE) * axis_size as f64).max(1))
}

/// `normalize_gemini_key`: a Gemini key name as a `freefall.act.keys` name,
/// or None. `windows`: the brain reads keys as on Windows (Python's
/// `sys.platform == "win32"`), where Backspace is `backspace`.
pub fn normalize_gemini_key(raw: &str, windows: bool) -> Option<String> {
    if raw == " " {
        return Some("space".into());
    }
    let token = lower(strip(raw));
    if token.is_empty() {
        return None;
    }
    if token == "delete" {
        // X11 / Playwright `Delete` is forward delete; macOS Backspace is `BackSpace`.
        return Some("forwarddelete".into());
    }
    let token = GEMINI_KEY_ALIASES
        .iter()
        .find(|(a, _)| *a == token)
        .map_or(token.clone(), |(_, v)| (*v).to_string());
    let key = normalize_key(&token, windows)?;
    // The command line is normalized again by the parser.
    Some(if windows && key == "delete" {
        "backspace".into()
    } else {
        key
    })
}

/// `_extract_xy`: the point at `x_key`/`y_key` in pixels, or None when
/// either is missing or invalid.
fn extract_xy(
    args: &Map<String, Value>,
    width: i64,
    height: i64,
    x_key: &str,
    y_key: &str,
) -> Option<(i64, i64)> {
    let (x, y) = (args.get(x_key)?, args.get(y_key)?);
    denormalize_point(x, y, width, height).ok()
}

/// `_unsupported_say`: the `say` line an action that cannot run becomes.
fn unsupported_say(name: &str, args: &Map<String, Value>, detail: &str) -> String {
    let mut bits = vec![format!("Unsupported Gemini action {name}")];
    if !detail.is_empty() {
        bits.push(detail.to_string());
    }
    if let Some(Value::String(intent)) = args.get("intent")
        && !strip(intent).is_empty()
    {
        bits.push(format!("intent: {}", strip(intent)));
    }
    format_say(&bits.join("; "))
}

/// One key from `args["key"]`, or the `say` line an unknown key becomes.
fn single_key(action: &str, data: &Map<String, Value>, windows: bool) -> Result<String, String> {
    let raw = data.get("key");
    match raw {
        Some(Value::String(s)) => normalize_gemini_key(s, windows),
        _ => None,
    }
    .ok_or_else(|| {
        let shown = raw.map_or_else(|| "None".to_string(), py_repr);
        unsupported_say(action, data, &format!("unknown key {shown}"))
    })
}

/// `action_to_lines`: one Gemini Computer Use function call as Freefall
/// command lines, each of which `parse_line` takes at `width` x `height`.
///
/// `require_confirmation_blocks`: a `require_confirmation` safety decision
/// stops the action (Python's default). `windows`: key names and the
/// select-all shortcut as on Windows (Python's `sys.platform == "win32"`).
pub fn action_to_lines(
    name: &str,
    args: Option<&Value>,
    width: i64,
    height: i64,
    require_confirmation_blocks: bool,
    windows: bool,
) -> Vec<String> {
    let action = lower(strip(name));
    let action = action.as_str();
    let empty = Map::new();
    let data = args.and_then(Value::as_object).unwrap_or(&empty);
    let say = |detail: &str| vec![unsupported_say(action, data, detail)];
    let xy = |xk: &str, yk: &str| extract_xy(data, width, height, xk, yk);

    // Gemini's safety decisions come before any action.
    if let Some(Value::Object(safety)) = data.get("safety_decision") {
        let decision = lower(strip(
            &safety.get("decision").map_or_else(String::new, py_str),
        ));
        let explanation = match safety.get("explanation") {
            Some(v) if is_truthy(v) => strip(&py_str(v)).to_string(),
            _ => String::new(),
        };
        if decision == "blocked" {
            let msg = if explanation.is_empty() {
                format!("Blocked action {action}")
            } else {
                format!("Blocked action {action}: {explanation}")
            };
            return vec![format_say(&msg)];
        }
        if decision == "require_confirmation" && require_confirmation_blocks {
            let msg = if explanation.is_empty() {
                format!("Confirmation required for {action}")
            } else {
                format!("Confirmation required for {action}: {explanation}")
            };
            return vec![format_say(&msg)];
        }
    }

    let point_line = |fmt: &dyn Fn(i64, i64) -> String| match xy("x", "y") {
        Some((x, y)) => vec![fmt(x, y)],
        None => say("missing or invalid x/y"),
    };

    match action {
        "click" | "click_at" => point_line(&|x, y| format!("click {x} {y}")),
        "double_click" => point_line(&|x, y| format!("double {x} {y}")),
        "triple_click" => point_line(&|x, y| format!("click {x} {y} left x3")),
        "right_click" => point_line(&|x, y| format!("click {x} {y} right")),
        "middle_click" => point_line(&|x, y| format!("click {x} {y} middle")),
        "move" | "hover_at" => point_line(&|x, y| format!("move {x} {y}")),
        "drag_and_drop" => {
            let start = xy("start_x", "start_y").or_else(|| xy("x", "y"));
            let end = xy("end_x", "end_y").or_else(|| xy("destination_x", "destination_y"));
            match (start, end) {
                (Some((sx, sy)), Some((ex, ey))) => vec![format!("drag {sx} {sy} {ex} {ey}")],
                _ => say("missing or invalid drag coordinates"),
            }
        }
        "scroll" | "scroll_at" | "scroll_document" => {
            let centre = || denormalize_point(&json!(500), &json!(500), width, height);
            let pt = if action == "scroll_document"
                && !data.contains_key("x")
                && !data.contains_key("y")
            {
                centre()
            } else {
                xy("x", "y").map_or_else(centre, Ok)
            };
            // Python raises here (a frame with no size); a say line instead.
            let (px, py) = match pt {
                Ok(p) => p,
                Err(e) => return say(&e),
            };
            let direction = lower(strip(
                &data
                    .get("direction")
                    .map_or_else(|| "down".to_string(), py_str),
            ));
            let default = json!(DEFAULT_SCROLL_MAGNITUDE);
            let raw_mag = data
                .get("magnitude_in_pixels")
                .or_else(|| data.get("magnitude"))
                .unwrap_or(&default);
            let delta = match direction.as_str() {
                "down" => denormalize_magnitude(raw_mag, height).map(|m| (0, m)),
                "up" => denormalize_magnitude(raw_mag, height).map(|m| (0, -m)),
                "right" => denormalize_magnitude(raw_mag, width).map(|m| (m, 0)),
                "left" => denormalize_magnitude(raw_mag, width).map(|m| (-m, 0)),
                _ => return say(&format!("unknown scroll direction {}", repr(&direction))),
            };
            match delta {
                Ok((dx, dy)) => vec![format!("scroll {px} {py} {dx} {dy}")],
                Err(e) => say(&e),
            }
        }
        "type" | "type_text_at" => {
            let mut lines = vec![];
            if data.contains_key("x") && data.contains_key("y") {
                match xy("x", "y") {
                    Some((x, y)) => lines.push(format!("click {x} {y}")),
                    None => return say("invalid x/y for type"),
                }
            }
            if truthy(data.get("clear_before_typing")) {
                lines.push(
                    if windows {
                        "press ctrl+a"
                    } else {
                        "press cmd+a"
                    }
                    .to_string(),
                );
                lines.push("press delete".to_string());
            }
            if let Some(Value::String(text)) = data.get("text") {
                let chars: Vec<char> = text.chars().collect();
                for chunk in chars.chunks(MAX_TYPE_CHARS) {
                    let part: String = chunk.iter().collect();
                    lines.push(format!("type {}", quote_arg(&part)));
                }
            }
            if truthy(data.get("press_enter")) {
                lines.push("press return".to_string());
            }
            if lines.is_empty() {
                return say("empty type text");
            }
            lines
        }
        "press_key" => match single_key(action, data, windows) {
            Ok(k) => vec![format!("press {k}")],
            Err(line) => vec![line],
        },
        "hotkey" | "key_combination" => {
            let raw = data.get("keys");
            let parts: Vec<String> = match raw {
                Some(Value::String(s)) => s
                    .split('+')
                    .filter(|p| !p.is_empty())
                    .map(str::to_string)
                    .collect(),
                Some(Value::Array(items)) => items.iter().map(py_str).collect(),
                _ => vec![],
            };
            if parts.is_empty() {
                return say("missing keys");
            }
            let mut keys = Vec::with_capacity(parts.len());
            for p in &parts {
                match normalize_gemini_key(p, windows) {
                    Some(k) => keys.push(k),
                    None => {
                        let shown = raw.map_or_else(|| "None".to_string(), py_repr);
                        return say(&format!("unknown key {} in {shown}", repr(p)));
                    }
                }
            }
            vec![format!("press {}", keys.join("+"))]
        }
        "key_down" => match single_key(action, data, windows) {
            Ok(k) => vec![format!("hold {k}")],
            Err(line) => vec![line],
        },
        "key_up" => match single_key(action, data, windows) {
            Ok(k) => vec![format!("release {k}")],
            Err(line) => vec![line],
        },
        "wait" | "wait_5_seconds" => {
            let raw_sec = if action == "wait_5_seconds" {
                json!(5)
            } else {
                data.get("seconds").cloned().unwrap_or(json!(1))
            };
            match number(&raw_sec) {
                Some(sec) => vec![format!(
                    "wait {}",
                    round(sec * 1000.0).clamp(0, MAX_WAIT_MS)
                )],
                None => say(&format!("invalid seconds {}", py_repr(&raw_sec))),
            }
        }
        "mouse_down" | "mouse_up" => {
            // `hold mouse` / `release mouse`, moving first when Gemini gives
            // a point (a move while the button is held is a drag).
            let button = lower(strip(
                &data
                    .get("button")
                    .map_or_else(|| "left".to_string(), py_str),
            ));
            let button = if ["left", "right", "middle"].contains(&button.as_str()) {
                button
            } else {
                "left".to_string()
            };
            let mut lines = vec![];
            if data.contains_key("x") || data.contains_key("y") {
                match xy("x", "y") {
                    Some((x, y)) => lines.push(format!("move {x} {y}")),
                    None => return say("invalid x/y"),
                }
            }
            lines.push(if action == "mouse_down" {
                format!("hold mouse {button}")
            } else {
                "release mouse".to_string()
            });
            lines
        }
        // Known actions with no command equivalent, and any unknown one:
        // always a `say` line, so nothing is dropped silently.
        _ => {
            let mut detail = vec![];
            match action {
                "long_press" => {
                    if let Some((x, y)) = xy("x", "y") {
                        detail.push(format!("at ({x}, {y})"));
                    }
                }
                "navigate" => {
                    if let Some(Value::String(url)) = data.get("url") {
                        detail.push(format!("url={url}"));
                    }
                }
                "open_app" => {
                    if let Some(Value::String(app)) = data.get("app_name") {
                        detail.push(format!("app={app}"));
                    }
                }
                _ => {}
            }
            let name = if action.is_empty() { "unknown" } else { action };
            vec![unsupported_say(name, data, &detail.join(", "))]
        }
    }
}

// ── Request ──────────────────────────────────────────────────────────────

/// A function the model may call beside the computer-use actions
/// (Python's `ToolSpec`).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Option<Value>,
}

/// What `build_payload` takes besides the turn.
#[derive(Debug, Clone)]
pub struct PayloadOptions<'a> {
    pub tools: &'a [ToolSpec],
    pub max_tokens: u32,
    pub environment: &'a str,
    pub excluded_predefined_functions: &'a [String],
    pub enable_prompt_injection_detection: Option<bool>,
    pub thinking_level: Option<&'a str>,
}

impl Default for PayloadOptions<'_> {
    fn default() -> Self {
        PayloadOptions {
            tools: &[],
            max_tokens: 800,
            environment: DEFAULT_ENVIRONMENT,
            excluded_predefined_functions: &[],
            enable_prompt_injection_detection: None,
            thinking_level: None,
        }
    }
}

/// `build_payload`: a `streamGenerateContent` request body with the
/// `computerUse` tool.
pub fn build_payload(messages: &[Message], images: &[Frame], opts: &PayloadOptions) -> Value {
    let system: Vec<&str> = messages
        .iter()
        .filter(|m| m.role == "system" && !m.content.is_empty())
        .map(|m| m.content.as_str())
        .collect();
    let mut contents: Vec<Value> = messages
        .iter()
        .filter(|m| m.role != "system")
        .map(|m| {
            let role = if m.role == "assistant" {
                "model"
            } else {
                "user"
            };
            json!({"role": role, "parts": [{"text": m.content}]})
        })
        .collect();

    if !images.is_empty() {
        if contents.last().is_none_or(|c| c["role"] != "user") {
            contents.push(json!({"role": "user", "parts": []}));
        }
        let mut parts: Vec<Value> = images
            .iter()
            .map(|f| json!({"inlineData": {"mimeType": "image/jpeg", "data": super::b64(f)}}))
            .collect();
        let last = contents.last_mut().expect("a user turn");
        parts.extend(last["parts"].as_array().cloned().unwrap_or_default());
        last["parts"] = Value::Array(parts);
    }

    if contents.is_empty() {
        contents.push(json!({
            "role": "user",
            "parts": [{"text": "Inspect the screen and choose the next action."}],
        }));
    }

    let mut cu = json!({"environment": opts.environment});
    if !opts.excluded_predefined_functions.is_empty() {
        cu["excludedPredefinedFunctions"] = json!(opts.excluded_predefined_functions);
    }
    if let Some(detect) = opts.enable_prompt_injection_detection {
        cu["enablePromptInjectionDetection"] = json!(detect);
    }

    let mut tools = vec![json!({"computerUse": cu})];
    if !opts.tools.is_empty() {
        let decls: Vec<Value> = opts
            .tools
            .iter()
            .map(|t| {
                let mut d = json!({"name": t.name, "description": t.description});
                if let Some(p) = &t.parameters
                    && is_truthy(p)
                {
                    d["parameters"] = p.clone();
                }
                d
            })
            .collect();
        tools.push(json!({"functionDeclarations": decls}));
    }

    // Thinking counts against maxOutputTokens (gemini.py `output_budget`).
    let level = opts.thinking_level.map(|l| json!({"thinkingLevel": l}));
    let mut generation = json!({
        "maxOutputTokens": super::gemini_output_budget(u64::from(opts.max_tokens), level.as_ref()),
    });
    if let Some(l) = level {
        generation["thinkingConfig"] = l;
    }

    let mut payload = json!({
        "contents": contents,
        "tools": tools,
        "generationConfig": generation,
    });
    if !system.is_empty() {
        payload["systemInstruction"] = json!({"parts": [{"text": system.join("\n\n")}]});
    }
    payload
}

// ── Provider ─────────────────────────────────────────────────────────────

/// A Gemini Computer Use model: Python's `GeminiComputerUseProvider`.
pub struct ComputerUse {
    model: String,
    pub environment: String,
    pub excluded_predefined_functions: Vec<String>,
    pub enable_prompt_injection_detection: Option<bool>,
    /// A `require_confirmation` safety decision stops the action.
    pub require_confirmation_blocks: bool,
    pub default_width: u32,
    pub default_height: u32,
    /// Key names and select-all as on Windows (Python's `sys.platform`).
    pub windows_keys: bool,
    /// The thinking level sent: dropped for good once the API refused it
    /// and the retry without it answered.
    thinking_level: Mutex<Option<String>>,
}

impl ComputerUse {
    /// The provider for `model` ("" is the default model; a `models/`
    /// prefix is dropped), thinking at the model's lowest-latency level.
    pub fn new(model: &str) -> ComputerUse {
        let model = if model.is_empty() {
            DEFAULT_MODEL
        } else {
            model
        };
        let model = model.strip_prefix("models/").unwrap_or(model).to_string();
        let thinking = super::gemini_thinking(&model).and_then(|t| {
            t.get("thinkingLevel")
                .and_then(Value::as_str)
                .map(String::from)
        });
        ComputerUse {
            model,
            environment: DEFAULT_ENVIRONMENT.to_string(),
            excluded_predefined_functions: vec![],
            enable_prompt_injection_detection: None,
            require_confirmation_blocks: true,
            default_width: DEFAULT_WIDTH,
            default_height: DEFAULT_HEIGHT,
            windows_keys: cfg!(windows),
            thinking_level: Mutex::new(thinking),
        }
    }

    /// A thinking level of its own instead of the model's default (None:
    /// send no thinking config).
    pub fn with_thinking_level(self, level: Option<&str>) -> ComputerUse {
        *self.thinking_level.lock().unwrap() = level.map(String::from);
        self
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// "gemini-computer-use:gemini-4-neon".
    pub fn name(&self) -> String {
        format!("gemini-computer-use:{}", self.model)
    }

    pub fn thinking_level(&self) -> Option<String> {
        self.thinking_level.lock().unwrap().clone()
    }

    /// One turn: each function call's command lines go to `emit` as the
    /// call arrives, each ending in "\n"; model text becomes `say` lines
    /// (at a line break, before the next call, and at the end). Stops
    /// reading when `emit` answers false. A 400 refusal of the thinking
    /// setting, before anything went out, is retried once without it.
    #[allow(clippy::too_many_arguments)]
    pub fn stream(
        &self,
        http: &Http,
        base_url: &str,
        key: Option<&str>,
        call: &ModelCall,
        max_tokens: u32,
        secrets: &[String],
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let key = key
            .filter(|k| !k.is_empty())
            .ok_or("no Gemini API key (set GEMINI_API_KEY)")?;
        let (width, height) = call
            .images
            .last()
            .map_or((self.default_width, self.default_height), |f| {
                (f.width, f.height)
            });
        let (width, height) = (i64::from(width), i64::from(height));
        let base = if base_url.is_empty() {
            DEFAULT_BASE_URL
        } else {
            base_url
        }
        .trim_end_matches('/');
        let url = format!("{base}/models/{}:streamGenerateContent?alt=sse", self.model);
        let headers = [
            ("x-goog-api-key", key.to_string()),
            ("content-type", "application/json".to_string()),
        ];
        let mut secrets = secrets.to_vec();
        if !secrets.iter().any(|s| s == key) {
            secrets.push(key.to_string());
        }
        let level = self.thinking_level();
        let mut payload = build_payload(
            &call.messages,
            &call.images,
            &PayloadOptions {
                tools: &[],
                max_tokens,
                environment: &self.environment,
                excluded_predefined_functions: &self.excluded_predefined_functions,
                enable_prompt_injection_detection: self.enable_prompt_injection_detection,
                thinking_level: level.as_deref(),
            },
        );

        let mut retried = false;
        loop {
            let mut yielded = false;
            let mut stopped = false;
            let mut text = String::new();
            let attempt = http
                .post(&url, &headers, &payload)
                .map_err(|f| failure_text(f, &url, &secrets, 400, true))
                .and_then(|mut stream| {
                    sse_json(&mut stream, |ev| {
                        if let Some(err) = ev.get("error") {
                            let empty = Map::new();
                            let err = err.as_object().unwrap_or(&empty);
                            let status = [err.get("status"), err.get("code")]
                                .into_iter()
                                .flatten()
                                .find(|v| is_truthy(v))
                                .map_or_else(|| "unknown".to_string(), py_str);
                            return Err(format!("Gemini Computer Use error: {status}"));
                        }
                        let candidates = ev.get("candidates").and_then(Value::as_array);
                        for cand in candidates.into_iter().flatten() {
                            let parts = cand
                                .get("content")
                                .and_then(|c| c.get("parts"))
                                .and_then(Value::as_array);
                            for part in parts.into_iter().flatten() {
                                if truthy(part.get("thought")) {
                                    continue;
                                }
                                let fc = part
                                    .get("functionCall")
                                    .filter(|v| is_truthy(v))
                                    .or_else(|| part.get("function_call"));
                                if let Some(Value::Object(fc)) = fc {
                                    if let Some(line) = flush_text(&mut text) {
                                        yielded = true;
                                        if !emit(&line) {
                                            stopped = true;
                                            return Ok(false);
                                        }
                                    }
                                    let name = fc.get("name").map_or_else(String::new, py_str);
                                    let lines = action_to_lines(
                                        &name,
                                        fc.get("args"),
                                        width,
                                        height,
                                        self.require_confirmation_blocks,
                                        self.windows_keys,
                                    );
                                    for line in lines {
                                        yielded = true;
                                        if !emit(&format!("{line}\n")) {
                                            stopped = true;
                                            return Ok(false);
                                        }
                                    }
                                    continue;
                                }
                                if let Some(Value::String(t)) = part.get("text")
                                    && !t.is_empty()
                                {
                                    text.push_str(t);
                                    if t.contains('\n')
                                        && let Some(line) = flush_text(&mut text)
                                    {
                                        yielded = true;
                                        if !emit(&line) {
                                            stopped = true;
                                            return Ok(false);
                                        }
                                    }
                                }
                            }
                        }
                        Ok(true)
                    })
                });
            match attempt {
                Ok(()) => {
                    if !stopped && let Some(line) = flush_text(&mut text) {
                        yielded = true;
                        emit(&line);
                    }
                    if retried && yielded {
                        *self.thinking_level.lock().unwrap() = None;
                    }
                    return Ok(());
                }
                // A bad request with a thinking setting, before anything
                // went out: once more without it.
                Err(e)
                    if !yielded
                        && e.starts_with("HTTP 400 from ")
                        && payload["generationConfig"]
                            .as_object_mut()
                            .and_then(|g| g.remove("thinkingConfig"))
                            .is_some() =>
                {
                    retried = true;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

/// `flush_text_buffer`: the model's text so far as one `say` line, or None
/// when it is only whitespace. The buffer is emptied either way.
fn flush_text(buf: &mut String) -> Option<String> {
    if buf.is_empty() {
        return None;
    }
    let combined = strip(buf).to_string();
    buf.clear();
    if combined.is_empty() {
        return None;
    }
    Some(format!("{}\n", format_say(&combined)))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, VecDeque};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use freefall_lines::{Parsed, parse_line};

    use super::*;

    const W: i64 = 1280;
    const H: i64 = 800;

    fn lines(action: &str, args: Value) -> Vec<String> {
        action_to_lines(action, Some(&args), W, H, true, false)
    }

    /// Each line parses as a command at `w` x `h` (the Python tests'
    /// round trip through `parse_line`).
    fn parses(line: &str, w: i64, h: i64, windows: bool) -> freefall_lines::Command {
        match parse_line(line, Some(w), Some(h), 0, None, windows) {
            Some(Parsed::Command(c)) => c,
            other => panic!("failed to parse {line:?}: {other:?}"),
        }
    }

    fn frame(width: u32, height: u32) -> Frame {
        Frame {
            seq: 1,
            t: 1.0,
            width,
            height,
            display: 0,
            jpeg: vec![0xff, 0xd8, 0xff, 0xd9],
            label: String::new(),
        }
    }

    fn msg(role: &'static str, content: &str) -> Message {
        Message {
            role,
            content: content.to_string(),
        }
    }

    // ── grid mapping (test_grid_denormalize_points_and_bounds) ───────────

    fn pt(x: Value, y: Value, w: i64, h: i64) -> (i64, i64) {
        denormalize_point(&x, &y, w, h).unwrap()
    }

    #[test]
    fn grid_maps_points_and_clamps_bounds() {
        assert_eq!(pt(json!(0), json!(0), 1280, 800), (0, 0));
        assert_eq!(pt(json!(500), json!(500), 1280, 800), (640, 400));
        assert_eq!(pt(json!(999), json!(999), 1280, 800), (1278, 799));
        // Out-of-range points clamp strictly inside [0, size - 1].
        assert_eq!(pt(json!(-25), json!(-1), 1280, 800), (0, 0));
        assert_eq!(pt(json!(1000), json!(1500), 1280, 800), (1278, 799));
        assert_eq!(denormalize_coord(&json!(999), 1), Ok(0));
        // Not 16:10.
        assert_eq!(pt(json!(250), json!(750), 1440, 900), (360, 675));
        assert_eq!(pt(json!(999), json!(999), 1440, 900), (1438, 899));
        // Floats truncate like int().
        assert_eq!(denormalize_coord(&json!(500.9), 1280), Ok(641));
    }

    #[test]
    fn scroll_magnitude_scales_and_rounds_halves_to_even() {
        assert_eq!(denormalize_magnitude(&json!(300), 800), Ok(240));
        assert!(denormalize_magnitude(&json!(1), 800).unwrap() >= 1);
        assert_eq!(denormalize_magnitude(&json!(0), 800), Ok(1));
        assert_eq!(denormalize_magnitude(&json!(1000), 800), Ok(800));
        assert_eq!(denormalize_magnitude(&json!(5000), 800), Ok(800));
        assert_eq!(denormalize_magnitude(&json!(-300), 800), Ok(240));
        // 0.625 * 4 = 2.5 exactly: Python's round gives 2.
        assert_eq!(denormalize_magnitude(&json!(625), 4), Ok(2));
        assert_eq!(denormalize_magnitude(&json!(875), 4), Ok(4));
    }

    #[test]
    fn grid_refuses_bad_values_and_sizes() {
        // NaN and infinity cannot be JSON: serde_json makes them null.
        for bad in [
            json!(f64::NAN),
            json!(f64::INFINITY),
            json!(true),
            json!("500"),
            Value::Null,
        ] {
            assert!(denormalize_coord(&bad, 1280).is_err(), "{bad}");
            assert!(denormalize_magnitude(&bad, 800).is_err(), "{bad}");
        }
        assert_eq!(
            denormalize_coord(&json!(true), 1280),
            Err("invalid coordinate: True".into())
        );
        assert_eq!(
            denormalize_coord(&json!("500"), 1280),
            Err("invalid coordinate: '500'".into())
        );
        assert_eq!(
            denormalize_coord(&json!(500), 0),
            Err("screenshot dimension must be positive, got 0".into())
        );
        assert_eq!(
            denormalize_magnitude(&json!(500), -1),
            Err("axis dimension must be positive, got -1".into())
        );
    }

    // ── supported actions (test_action_to_lines_supported_actions) ───────

    #[test]
    fn supported_actions_become_command_lines() {
        let cases: Vec<(&str, Value, Vec<&str>)> = vec![
            (
                "click",
                json!({"x": 500, "y": 250, "intent": "Click search"}),
                vec!["click 640 200"],
            ),
            ("click_at", json!({"x": 0, "y": 999}), vec!["click 0 799"]),
            (
                "double_click",
                json!({"x": 100, "y": 200}),
                vec!["double 128 160"],
            ),
            (
                "triple_click",
                json!({"x": 100, "y": 200}),
                vec!["click 128 160 left x3"],
            ),
            (
                "right_click",
                json!({"x": 250, "y": 500}),
                vec!["click 320 400 right"],
            ),
            (
                "middle_click",
                json!({"x": 250, "y": 500}),
                vec!["click 320 400 middle"],
            ),
            ("move", json!({"x": 750, "y": 125}), vec!["move 960 100"]),
            (
                "hover_at",
                json!({"x": 750, "y": 125}),
                vec!["move 960 100"],
            ),
            (
                "drag_and_drop",
                json!({"start_x": 100, "start_y": 200, "end_x": 500, "end_y": 600}),
                vec!["drag 128 160 640 480"],
            ),
            (
                "drag_and_drop",
                json!({"x": 100, "y": 200, "destination_x": 500, "destination_y": 600}),
                vec!["drag 128 160 640 480"],
            ),
            (
                "scroll",
                json!({"x": 500, "y": 500, "direction": "down", "magnitude_in_pixels": 300}),
                vec!["scroll 640 400 0 240"],
            ),
            (
                "scroll",
                json!({"x": 500, "y": 500, "direction": "up", "magnitude_in_pixels": 250}),
                vec!["scroll 640 400 0 -200"],
            ),
            (
                "scroll",
                json!({"x": 500, "y": 500, "direction": "right", "magnitude_in_pixels": 250}),
                vec!["scroll 640 400 320 0"],
            ),
            (
                "scroll",
                json!({"x": 500, "y": 500, "direction": "left", "magnitude_in_pixels": 250}),
                vec!["scroll 640 400 -320 0"],
            ),
            (
                "scroll_document",
                json!({"direction": "down", "magnitude": 500}),
                vec!["scroll 640 400 0 400"],
            ),
            (
                "type",
                json!({"text": "hello \"world\"", "press_enter": true}),
                vec!["type \"hello \\\"world\\\"\"", "press return"],
            ),
            (
                "type",
                json!({"x": 500, "y": 100, "text": "Freefall", "clear_before_typing": true}),
                vec![
                    "click 640 80",
                    "press cmd+a",
                    "press delete",
                    "type \"Freefall\"",
                ],
            ),
            ("press_key", json!({"key": "Enter"}), vec!["press return"]),
            (
                "press_key",
                json!({"key": "BackSpace"}),
                vec!["press delete"],
            ),
            (
                "press_key",
                json!({"key": "Delete"}),
                vec!["press forwarddelete"],
            ),
            ("press_key", json!({"key": "ArrowUp"}), vec!["press up"]),
            ("press_key", json!({"key": " "}), vec!["press space"]),
            (
                "hotkey",
                json!({"keys": ["Meta", "Shift", "t"]}),
                vec!["press cmd+shift+t"],
            ),
            (
                "key_combination",
                json!({"keys": "Control_L+c"}),
                vec!["press control+c"],
            ),
            ("key_down", json!({"key": "Shift_L"}), vec!["hold shift"]),
            ("key_up", json!({"key": "Shift_L"}), vec!["release shift"]),
            ("wait", json!({"seconds": 1.5}), vec!["wait 1500"]),
            ("wait", json!({"seconds": 99}), vec!["wait 10000"]),
            ("wait_5_seconds", json!({}), vec!["wait 5000"]),
        ];
        for (action, args, expected) in cases {
            let got = lines(action, args.clone());
            assert_eq!(got, expected, "{action} {args}");
            for line in &got {
                parses(line, W, H, false);
            }
        }
    }

    #[test]
    fn windows_keys_and_select_all() {
        let win =
            |action: &str, args: Value| action_to_lines(action, Some(&args), W, H, true, true);
        assert_eq!(
            win("press_key", json!({"key": "BackSpace"})),
            ["press backspace"]
        );
        assert_eq!(
            win("press_key", json!({"key": "Delete"})),
            ["press forwarddelete"]
        );
        let typed = win("type", json!({"text": "a", "clear_before_typing": true}));
        assert_eq!(typed, ["press ctrl+a", "press delete", "type \"a\""]);
        for line in &typed {
            parses(line, W, H, true);
        }
    }

    // ── mouse hold (test_mouse_hold.py) ──────────────────────────────────

    #[test]
    fn mouse_down_and_up_map_to_hold_and_release() {
        assert_eq!(
            lines("mouse_down", json!({"x": 500, "y": 500})),
            ["move 640 400", "hold mouse left"]
        );
        assert_eq!(
            lines("mouse_up", json!({"x": 500, "y": 500})),
            ["move 640 400", "release mouse"]
        );
        assert_eq!(lines("mouse_up", json!({})), ["release mouse"]);
        for line in ["move 640 400", "hold mouse left", "release mouse"] {
            parses(line, W, H, false);
        }
    }

    #[test]
    fn mouse_buttons_and_bad_points() {
        assert_eq!(
            lines("mouse_down", json!({"button": " Right "})),
            ["hold mouse right"]
        );
        assert_eq!(
            lines("mouse_down", json!({"button": "thumb"})),
            ["hold mouse left"]
        );
        assert_eq!(
            lines("mouse_down", json!({"button": 3})),
            ["hold mouse left"]
        );
        parses("hold mouse right", W, H, false);
        // One coordinate alone is no point.
        let only_x = lines("mouse_up", json!({"x": 10}));
        assert_eq!(
            only_x,
            [r#"say "Unsupported Gemini action mouse_up; invalid x/y""#]
        );
    }

    // ── unsupported actions (test_unsupported_and_unknown_actions_become_say_lines)

    #[test]
    fn unsupported_and_unknown_actions_become_say_lines() {
        let cases: Vec<(&str, Value)> = vec![
            ("take_screenshot", json!({"intent": "Refresh view"})),
            ("navigate", json!({"url": "https://example.com"})),
            ("go_back", json!({})),
            ("go_forward", json!({})),
            ("open_app", json!({"app_name": "Safari"})),
            ("list_apps", json!({})),
            ("long_press", json!({"x": 200, "y": 300, "seconds": 2})),
            (
                "completely_unknown_future_action",
                json!({"foo": "bar", "intent": "Try new thing"}),
            ),
            ("click", json!({"intent": "Missing coordinates"})),
            ("press_key", json!({"key": "HyperKey999"})),
            ("hotkey", json!({"keys": ["cmd", "NotARealKey"]})),
            (
                "scroll",
                json!({"x": 500, "y": 500, "direction": "diagonal"}),
            ),
            ("type", json!({"text": ""})),
        ];
        for (action, args) in cases {
            let got = lines(action, args.clone());
            assert_eq!(got.len(), 1, "{action} {args}");
            assert!(got[0].starts_with("say \""), "{got:?}");
            let c = parses(&got[0], W, H, false);
            assert_eq!(c.verb, "say");
            let text = c.args["text"].as_str().unwrap();
            assert!(text.contains(action), "{text}");
        }
    }

    #[test]
    fn say_lines_carry_their_detail_and_intent() {
        assert_eq!(
            lines(
                "navigate",
                json!({"url": "https://example.com", "intent": " Open it "})
            ),
            [
                r#"say "Unsupported Gemini action navigate; url=https://example.com; intent: Open it""#
            ]
        );
        assert_eq!(
            lines("open_app", json!({"app_name": "Safari"})),
            [r#"say "Unsupported Gemini action open_app; app=Safari""#]
        );
        assert_eq!(
            lines("long_press", json!({"x": 200, "y": 300})),
            [r#"say "Unsupported Gemini action long_press; at (256, 240)""#]
        );
        assert_eq!(
            lines("long_press", json!({})),
            [r#"say "Unsupported Gemini action long_press""#]
        );
        assert_eq!(
            lines("go_back", json!({"intent": "   "})),
            [r#"say "Unsupported Gemini action go_back""#]
        );
        assert_eq!(
            action_to_lines("  ", None, W, H, true, false),
            [r#"say "Unsupported Gemini action unknown""#]
        );
        // The action name is matched trimmed and in lower case.
        assert_eq!(lines(" CLICK_AT ", json!({"x": 0, "y": 0})), ["click 0 0"]);
        // Arguments that are not an object count as none.
        assert_eq!(
            action_to_lines("click", Some(&json!([1, 2])), W, H, true, false),
            [r#"say "Unsupported Gemini action click; missing or invalid x/y""#]
        );
    }

    #[test]
    fn key_errors_show_the_python_repr() {
        assert_eq!(
            lines("press_key", json!({"key": "HyperKey999"})),
            [r#"say "Unsupported Gemini action press_key; unknown key 'HyperKey999'""#]
        );
        assert_eq!(
            lines("press_key", json!({})),
            [r#"say "Unsupported Gemini action press_key; unknown key None""#]
        );
        assert_eq!(
            lines("key_down", json!({"key": 5})),
            [r#"say "Unsupported Gemini action key_down; unknown key 5""#]
        );
        assert_eq!(
            lines("key_up", json!({"key": ""})),
            [r#"say "Unsupported Gemini action key_up; unknown key ''""#]
        );
        assert_eq!(
            lines("hotkey", json!({"keys": ["cmd", "NotARealKey"]})),
            [
                r#"say "Unsupported Gemini action hotkey; unknown key 'NotARealKey' in ['cmd', 'NotARealKey']""#
            ]
        );
        assert_eq!(
            lines("hotkey", json!({"keys": "cmd+Nope"})),
            [r#"say "Unsupported Gemini action hotkey; unknown key 'Nope' in 'cmd+Nope'""#]
        );
        for args in [
            json!({}),
            json!({"keys": []}),
            json!({"keys": "+"}),
            json!({"keys": 7}),
        ] {
            assert_eq!(
                lines("hotkey", args),
                [r#"say "Unsupported Gemini action hotkey; missing keys""#]
            );
        }
    }

    #[test]
    fn scroll_defaults_and_errors() {
        // No direction is down; no magnitude is 300; no point is the centre.
        assert_eq!(lines("scroll", json!({})), ["scroll 640 400 0 240"]);
        assert_eq!(
            lines("scroll_at", json!({"x": "bad", "y": 1})),
            ["scroll 640 400 0 240"]
        );
        // scroll_document with a point uses it.
        assert_eq!(
            lines(
                "scroll_document",
                json!({"x": 0, "y": 0, "direction": "UP"})
            ),
            ["scroll 0 0 0 -240"]
        );
        // magnitude_in_pixels wins over magnitude, even when null.
        assert_eq!(
            lines(
                "scroll",
                json!({"magnitude_in_pixels": 100, "magnitude": 900})
            ),
            ["scroll 640 400 0 80"]
        );
        assert_eq!(
            lines(
                "scroll",
                json!({"magnitude_in_pixels": null, "magnitude": 900})
            ),
            [r#"say "Unsupported Gemini action scroll; invalid scroll magnitude: None""#]
        );
        assert_eq!(
            lines("scroll", json!({"direction": "diagonal"})),
            [r#"say "Unsupported Gemini action scroll; unknown scroll direction 'diagonal'""#]
        );
        assert_eq!(
            lines("scroll", json!({"direction": null})),
            [r#"say "Unsupported Gemini action scroll; unknown scroll direction 'none'""#]
        );
        // A frame with no size: Python raises, Rust says so.
        assert_eq!(
            action_to_lines("scroll", Some(&json!({})), 0, 0, true, false),
            [
                r#"say "Unsupported Gemini action scroll; screenshot dimension must be positive, got 0""#
            ]
        );
    }

    #[test]
    fn drag_needs_both_ends() {
        assert_eq!(
            lines("drag_and_drop", json!({"start_x": 1, "start_y": 2})),
            [
                r#"say "Unsupported Gemini action drag_and_drop; missing or invalid drag coordinates""#
            ]
        );
        assert_eq!(
            lines(
                "drag_and_drop",
                json!({"x": 0, "y": 0, "end_x": 999, "end_y": 999})
            ),
            ["drag 0 0 1278 799"]
        );
    }

    #[test]
    fn typing_chunks_long_text_and_refuses_bad_points() {
        let long = "é".repeat(MAX_TYPE_CHARS + 5);
        let got = lines("type_text_at", json!({"text": long}));
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], format!("type \"{}\"", "é".repeat(MAX_TYPE_CHARS)));
        assert_eq!(got[1], format!("type \"{}\"", "é".repeat(5)));
        for line in &got {
            parses(line, W, H, false);
        }
        assert_eq!(
            lines("type", json!({"x": "a", "y": 1, "text": "hi"})),
            [r#"say "Unsupported Gemini action type; invalid x/y for type""#]
        );
        // Only x: no click, the text alone.
        assert_eq!(
            lines("type", json!({"x": 1, "text": "hi"})),
            ["type \"hi\""]
        );
        assert_eq!(
            lines("type", json!({"press_enter": true})),
            ["press return"]
        );
        assert_eq!(
            lines("type", json!({"text": "a\tb\r\nc"})),
            [r#"type "a\tb\nc""#]
        );
        assert_eq!(
            lines("type", json!({"text": 5})),
            [r#"say "Unsupported Gemini action type; empty type text""#]
        );
    }

    #[test]
    fn waits_clamp_and_refuse_non_numbers() {
        assert_eq!(lines("wait", json!({})), ["wait 1000"]);
        assert_eq!(lines("wait", json!({"seconds": -3})), ["wait 0"]);
        assert_eq!(lines("wait", json!({"seconds": 0.25})), ["wait 250"]);
        // 0.0625 s is 62.5 ms exactly: Python's round gives 62.
        assert_eq!(lines("wait", json!({"seconds": 0.0625})), ["wait 62"]);
        assert_eq!(
            lines("wait_5_seconds", json!({"seconds": 1})),
            ["wait 5000"]
        );
        assert_eq!(
            lines("wait", json!({"seconds": "2"})),
            [r#"say "Unsupported Gemini action wait; invalid seconds '2'""#]
        );
        assert_eq!(
            lines("wait", json!({"seconds": true})),
            [r#"say "Unsupported Gemini action wait; invalid seconds True""#]
        );
        assert_eq!(
            lines("wait", json!({"seconds": null})),
            [r#"say "Unsupported Gemini action wait; invalid seconds None""#]
        );
    }

    // ── safety decisions (test_safety_decision_handling) ─────────────────

    #[test]
    fn safety_decisions_block_or_ask() {
        let blocked = lines(
            "click",
            json!({"x": 500, "y": 500,
                   "safety_decision": {"decision": "blocked", "explanation": "Disallowed site"}}),
        );
        assert_eq!(blocked, [r#"say "Blocked action click: Disallowed site""#]);

        let confirm = lines(
            "click",
            json!({"x": 500, "y": 500,
                   "safety_decision": {"decision": "require_confirmation", "explanation": "Sends payment"}}),
        );
        assert_eq!(confirm.len(), 1);
        assert!(confirm[0].contains("Confirmation required"), "{confirm:?}");
        assert_eq!(
            confirm,
            [r#"say "Confirmation required for click: Sends payment""#]
        );

        let allowed = action_to_lines(
            "click",
            Some(&json!({"x": 500, "y": 500,
                   "safety_decision": {"decision": "require_confirmation", "explanation": "Ok"}})),
            W,
            H,
            false,
            false,
        );
        assert_eq!(allowed, ["click 640 400"]);
        for line in blocked.iter().chain(&confirm) {
            assert_eq!(parses(line, W, H, false).verb, "say");
        }
    }

    #[test]
    fn safety_decision_edge_cases() {
        // No explanation; the decision matched trimmed, in lower case.
        assert_eq!(
            lines(
                "type_text_at",
                json!({"text": "x", "safety_decision": {"decision": " BLOCKED "}})
            ),
            [r#"say "Blocked action type_text_at""#]
        );
        assert_eq!(
            lines(
                "drag_and_drop",
                json!({"safety_decision": {"decision": "require_confirmation", "explanation": null}})
            ),
            [r#"say "Confirmation required for drag_and_drop""#]
        );
        // Blocked is a say even for an action that is not known.
        assert_eq!(
            lines(
                "navigate",
                json!({"safety_decision": {"decision": "blocked", "explanation": "  no  "}})
            ),
            [r#"say "Blocked action navigate: no""#]
        );
        // Any other decision, or one that is not an object, lets it run.
        assert_eq!(
            lines(
                "click",
                json!({"x": 0, "y": 0, "safety_decision": {"decision": "allowed"}})
            ),
            ["click 0 0"]
        );
        assert_eq!(
            lines(
                "click",
                json!({"x": 0, "y": 0, "safety_decision": "blocked"})
            ),
            ["click 0 0"]
        );
    }

    // ── keys (test_normalize_gemini_key_aliases) ─────────────────────────

    #[test]
    fn gemini_key_aliases() {
        let k = |raw| normalize_gemini_key(raw, false);
        assert_eq!(k("Control_L").as_deref(), Some("control"));
        assert_eq!(k("Super_L").as_deref(), Some("cmd"));
        assert_eq!(k("Alt_R").as_deref(), Some("rightoption"));
        assert_eq!(k("BackSpace").as_deref(), Some("delete"));
        assert_eq!(
            normalize_gemini_key("BackSpace", true).as_deref(),
            Some("backspace")
        );
        assert_eq!(k("Delete").as_deref(), Some("forwarddelete"));
        assert_eq!(
            normalize_gemini_key("Delete", true).as_deref(),
            Some("forwarddelete")
        );
        assert_eq!(k("UnknownKeyXYZ"), None);
        assert_eq!(k(" ").as_deref(), Some("space"));
        assert_eq!(k("   "), None);
        assert_eq!(k(""), None);
        assert_eq!(k("Prior").as_deref(), Some("pageup"));
        assert_eq!(k("bracketleft").as_deref(), Some("["));
        // Every alias lands on a key the command grammar knows.
        for (alias, canon) in GEMINI_KEY_ALIASES {
            assert_eq!(k(alias).as_deref(), Some(*canon), "{alias}");
        }
    }

    #[test]
    fn quoting_and_say() {
        assert_eq!(quote_arg(r#"a\b"c"#), r#""a\\b\"c""#);
        assert_eq!(quote_arg("a\r\nb\rc\nd\te"), r#""a\nb\nc\nd\te""#);
        assert_eq!(
            format_say("  two\n words\t here "),
            r#"say "two words here""#
        );
        assert_eq!(format_say(" \n "), r#"say "action noted""#);
    }

    // ── request body (test_build_payload_minimal, thinking budget) ───────

    #[test]
    fn minimal_payload() {
        let p = build_payload(&[], &[], &PayloadOptions::default());
        assert_eq!(p["contents"][0]["role"], "user");
        assert_eq!(
            p["contents"][0]["parts"][0]["text"],
            "Inspect the screen and choose the next action."
        );
        assert_eq!(
            p["tools"],
            json!([{"computerUse": {"environment": DEFAULT_ENVIRONMENT}}])
        );
        assert_eq!(
            p["generationConfig"],
            json!({"maxOutputTokens": 800 + 2048})
        );
        assert!(p.get("systemInstruction").is_none());
    }

    #[test]
    fn computer_use_gets_the_same_thinking_room() {
        let msgs = [msg("user", "go")];
        let budget = |level| {
            let opts = PayloadOptions {
                thinking_level: level,
                ..PayloadOptions::default()
            };
            build_payload(&msgs, &[], &opts)["generationConfig"].clone()
        };
        assert_eq!(
            budget(Some("low")),
            json!({"maxOutputTokens": 2848, "thinkingConfig": {"thinkingLevel": "low"}})
        );
        assert_eq!(
            budget(Some("minimal")),
            json!({"maxOutputTokens": 800, "thinkingConfig": {"thinkingLevel": "minimal"}})
        );
    }

    #[test]
    fn payload_shape() {
        let messages = [
            msg("system", "Act safely."),
            msg("system", ""),
            msg("system", "Be brief."),
            msg("user", "Search"),
            msg("assistant", "click 1 1"),
        ];
        let tools = [
            ToolSpec {
                name: "yield_to_user".into(),
                description: "Ask human".into(),
                parameters: None,
            },
            ToolSpec {
                name: "note".into(),
                description: "Keep a note".into(),
                parameters: Some(json!({"type": "object"})),
            },
            ToolSpec {
                name: "empty".into(),
                description: "".into(),
                parameters: Some(json!({})),
            },
        ];
        let excluded = ["open_app".to_string()];
        let opts = PayloadOptions {
            tools: &tools,
            max_tokens: 512,
            excluded_predefined_functions: &excluded,
            enable_prompt_injection_detection: Some(false),
            ..PayloadOptions::default()
        };
        let p = build_payload(&messages, &[frame(1440, 900), frame(10, 10)], &opts);
        assert_eq!(
            p["systemInstruction"],
            json!({"parts": [{"text": "Act safely.\n\nBe brief."}]})
        );
        let contents = p["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 3);
        assert_eq!(
            contents[0],
            json!({"role": "user", "parts": [{"text": "Search"}]})
        );
        assert_eq!(
            contents[1],
            json!({"role": "model", "parts": [{"text": "click 1 1"}]})
        );
        // The images go in a new user turn, as the last turn is the model's.
        let image = json!({"inlineData": {"mimeType": "image/jpeg", "data": "/9j/2Q=="}});
        assert_eq!(
            contents[2],
            json!({"role": "user", "parts": [image, image]})
        );
        assert_eq!(
            p["tools"],
            json!([
                {"computerUse": {
                    "environment": DEFAULT_ENVIRONMENT,
                    "excludedPredefinedFunctions": ["open_app"],
                    "enablePromptInjectionDetection": false,
                }},
                {"functionDeclarations": [
                    {"name": "yield_to_user", "description": "Ask human"},
                    {"name": "note", "description": "Keep a note", "parameters": {"type": "object"}},
                    {"name": "empty", "description": ""},
                ]},
            ])
        );
        assert_eq!(
            p["generationConfig"],
            json!({"maxOutputTokens": 512 + 2048})
        );

        // Images go before the text of a last user turn.
        let p = build_payload(
            &[msg("user", "hi")],
            &[frame(1, 1)],
            &PayloadOptions::default(),
        );
        assert_eq!(
            p["contents"],
            json!([{"role": "user", "parts": [image, {"text": "hi"}]}])
        );
    }

    // ── provider (factories, thinking defaults) ──────────────────────────

    #[test]
    fn provider_names_models_and_thinking() {
        let cu = ComputerUse::new("");
        assert_eq!(cu.model(), DEFAULT_MODEL);
        assert_eq!(cu.name(), format!("gemini-computer-use:{DEFAULT_MODEL}"));
        assert_eq!(
            ComputerUse::new("models/gemini-4-carbon").model(),
            "gemini-4-carbon"
        );
        assert_eq!(
            ComputerUse::new("gemini-4-neon")
                .thinking_level()
                .as_deref(),
            Some("low")
        );
        assert_eq!(
            ComputerUse::new("gemini-3.5-flash-lite")
                .thinking_level()
                .as_deref(),
            Some("minimal")
        );
        // A thinking budget, not a level: none is sent.
        assert_eq!(ComputerUse::new("gemini-2.5-flash").thinking_level(), None);
        assert_eq!(
            ComputerUse::new("gemini-4-neon")
                .with_thinking_level(None)
                .thinking_level(),
            None
        );
        assert!(cu.require_confirmation_blocks);
        assert_eq!((cu.default_width, cu.default_height), (1280, 800));
        assert_eq!(cu.windows_keys, cfg!(windows));
    }

    // ── streaming against a local server ─────────────────────────────────

    struct Seen {
        path: String,
        headers: BTreeMap<String, String>,
        body: Value,
    }

    /// A server on 127.0.0.1 answering each request with the next reply
    /// (status, content type, body).
    fn serve(replies: Vec<(u16, &str, String)>) -> (String, Arc<Mutex<Vec<Seen>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!(
            "http://127.0.0.1:{}/v1beta",
            listener.local_addr().unwrap().port()
        );
        let seen = Arc::new(Mutex::new(vec![]));
        let shared = seen.clone();
        let mut replies: VecDeque<(u16, String, String)> = replies
            .into_iter()
            .map(|(s, t, b)| (s, t.to_string(), b))
            .collect();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut conn) = conn else { continue };
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                let mut headers = BTreeMap::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                    }
                }
                let length: usize = headers
                    .get("content-length")
                    .map_or(0, |l| l.parse().unwrap());
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                shared.lock().unwrap().push(Seen {
                    path,
                    headers,
                    body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                });
                let Some((status, ctype, body)) = replies.pop_front() else {
                    break;
                };
                let head = format!(
                    "HTTP/1.1 {status} Reply\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = conn.write_all(head.as_bytes());
                let _ = conn.write_all(body.as_bytes());
            }
        });
        (base, seen)
    }

    fn sse(events: &[Value]) -> String {
        events.iter().map(|e| format!("data: {e}\n\n")).collect()
    }

    fn run(
        cu: &ComputerUse,
        base: &str,
        key: Option<&str>,
        call: &ModelCall,
    ) -> (Vec<String>, Result<(), String>) {
        let http = Http::new("pilot-brain-test");
        let mut chunks = vec![];
        let result = cu.stream(&http, base, key, call, 512, &[], &mut |t| {
            chunks.push(t.to_string());
            true
        });
        (chunks, result)
    }

    fn call_at(width: u32, height: u32) -> ModelCall {
        ModelCall {
            messages: vec![
                msg("system", "Act safely."),
                msg("user", "Search for Freefall"),
            ],
            images: vec![frame(width, height)],
        }
    }

    #[test]
    fn stream_maps_function_calls_and_sends_the_request_shape() {
        let events = [
            json!({"candidates": [{"content": {"parts": [
                {"text": "Internal reasoning", "thought": true},
                {"functionCall": {"name": "click", "args": {"x": 500, "y": 250, "intent": "Focus search"}}},
            ]}}]}),
            json!({"candidates": [{"content": {"parts": [
                {"functionCall": {"name": "type", "args": {"text": "Freefall", "press_enter": true}}},
                {"functionCall": {"name": "teleport_cursor", "args": {"intent": "Unknown tool test"}}},
            ]}}], "usageMetadata": {"promptTokenCount": 1200, "candidatesTokenCount": 45}}),
        ];
        let (base, seen) = serve(vec![(200, "text/event-stream", sse(&events))]);
        let mut cu = ComputerUse::new("gemini-4-neon");
        cu.enable_prompt_injection_detection = Some(true);
        let (chunks, result) = run(&cu, &base, Some("super-secret-token"), &call_at(1440, 900));
        result.unwrap();

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        let req = &seen[0];
        assert_eq!(
            req.path,
            "/v1beta/models/gemini-4-neon:streamGenerateContent?alt=sse"
        );
        assert!(!req.path.contains("super-secret-token"));
        assert_eq!(req.headers["x-goog-api-key"], "super-secret-token");
        assert_eq!(
            req.body["systemInstruction"]["parts"][0]["text"],
            "Act safely."
        );
        assert_eq!(
            req.body["tools"][0],
            json!({"computerUse": {"environment": DEFAULT_ENVIRONMENT, "enablePromptInjectionDetection": true}})
        );
        assert_eq!(
            req.body["contents"][0]["parts"][0]["inlineData"]["mimeType"],
            "image/jpeg"
        );
        assert_eq!(
            req.body["generationConfig"]["thinkingConfig"],
            json!({"thinkingLevel": "low"})
        );

        // Thought text never appears; 1440x900: (500, 250) -> (720, 225).
        let joined = chunks.concat();
        assert!(!joined.contains("Internal reasoning"));
        assert!(chunks.iter().all(|c| c.ends_with('\n')));
        let got: Vec<&str> = joined.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(got[0], "click 720 225");
        assert_eq!(got[1], "type \"Freefall\"");
        assert_eq!(got[2], "press return");
        assert!(got[3].starts_with("say \"Unsupported Gemini action teleport_cursor"));
        assert_eq!(got.len(), 4);
        for line in got {
            parses(line, 1440, 900, false);
        }
    }

    #[test]
    fn text_becomes_say_lines_at_breaks_calls_and_the_end() {
        let events = [json!({"candidates": [{"content": {"parts": [
            {"text": "Looking at"}, {"text": " the screen.\n"},
            {"text": "Now  clicking"},
            {"function_call": {"name": "click_at", "args": {"x": 500, "y": 500}}},
            {"functionCall": {}, "text": "   "},
            {"text": "All done"},
        ]}}]})];
        let (base, _) = serve(vec![(200, "text/event-stream", sse(&events))]);
        let cu = ComputerUse::new("gemini-4-neon");
        let (chunks, result) = run(&cu, &base, Some("k"), &call_at(1280, 800));
        result.unwrap();
        assert_eq!(
            chunks,
            [
                "say \"Looking at the screen.\"\n",
                "say \"Now clicking\"\n",
                "click 640 400\n",
                "say \"All done\"\n",
            ]
        );
    }

    #[test]
    fn stream_stops_when_emit_says_so() {
        let events = [json!({"candidates": [{"content": {"parts": [
            {"functionCall": {"name": "type", "args": {"text": "a", "press_enter": true}}},
            {"functionCall": {"name": "click", "args": {"x": 1, "y": 1}}},
            {"text": "trailing"},
        ]}}]})];
        let (base, _) = serve(vec![(200, "text/event-stream", sse(&events))]);
        let cu = ComputerUse::new("gemini-4-neon");
        let http = Http::new("pilot-brain-test");
        let mut chunks = vec![];
        cu.stream(
            &http,
            &base,
            Some("k"),
            &call_at(1280, 800),
            512,
            &[],
            &mut |t| {
                chunks.push(t.to_string());
                false
            },
        )
        .unwrap();
        assert_eq!(chunks, ["type \"a\"\n"]);
    }

    #[test]
    fn missing_key_is_refused_before_any_call() {
        let cu = ComputerUse::new("");
        for key in [None, Some("")] {
            let (chunks, result) = run(&cu, "http://127.0.0.1:9", key, &call_at(1280, 800));
            assert!(chunks.is_empty());
            let err = result.unwrap_err();
            assert!(err.contains("GEMINI_API_KEY"), "{err}");
        }
    }

    #[test]
    fn errors_do_not_leak_the_key() {
        let body = json!({"error": {"status": "PERMISSION_DENIED", "message": "key do-not-leak-me is bad"}});
        let (base, _) = serve(vec![(403, "application/json", body.to_string())]);
        let cu = ComputerUse::new("");
        let (chunks, result) = run(&cu, &base, Some("do-not-leak-me"), &call_at(1280, 800));
        assert!(chunks.is_empty());
        let err = result.unwrap_err();
        assert!(err.starts_with("HTTP 403 from 127.0.0.1: "), "{err}");
        assert!(!err.contains("do-not-leak-me"), "{err}");
    }

    #[test]
    fn stream_error_events_name_their_status() {
        for (error, shown) in [
            (
                json!({"status": "RESOURCE_EXHAUSTED", "code": 429}),
                "RESOURCE_EXHAUSTED",
            ),
            (json!({"status": "", "code": 429}), "429"),
            (json!({}), "unknown"),
            (json!("boom"), "unknown"),
        ] {
            let (base, _) = serve(vec![(
                200,
                "text/event-stream",
                sse(&[json!({"error": error})]),
            )]);
            let cu = ComputerUse::new("gemini-4-neon");
            let (_, result) = run(&cu, &base, Some("k"), &call_at(1280, 800));
            assert_eq!(
                result.unwrap_err(),
                format!("Gemini Computer Use error: {shown}")
            );
        }
    }

    #[test]
    fn thinking_refused_with_400_is_retried_once_without_it() {
        let refused =
            json!({"error": {"message": "Request contains an invalid argument."}}).to_string();
        let ok = sse(&[json!({"candidates": [{"content": {"parts": [
            {"functionCall": {"name": "click", "args": {"x": 500, "y": 500}}},
        ]}}]})]);
        let (base, seen) = serve(vec![
            (400, "application/json", refused.clone()),
            (200, "text/event-stream", ok),
        ]);
        let cu = ComputerUse::new("gemini-4-neon");
        let (chunks, result) = run(&cu, &base, Some("k"), &call_at(1280, 800));
        result.unwrap();
        assert_eq!(chunks, ["click 640 400\n"]);
        let thinking: Vec<Value> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.body["generationConfig"]["thinkingConfig"].clone())
            .collect();
        assert_eq!(thinking, [json!({"thinkingLevel": "low"}), Value::Null]);
        // Dropped for good: the next turn sends none.
        assert_eq!(cu.thinking_level(), None);

        // With no thinking to drop, a 400 is the error.
        let (base, seen) = serve(vec![(400, "application/json", refused)]);
        let cu = ComputerUse::new("gemini-4-neon").with_thinking_level(None);
        let (_, result) = run(&cu, &base, Some("k"), &call_at(1280, 800));
        assert!(result.unwrap_err().starts_with("HTTP 400 from "));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn no_image_uses_the_default_size() {
        let events = [json!({"candidates": [{"content": {"parts": [
            {"functionCall": {"name": "click", "args": {"x": 999, "y": 999}}},
        ]}}]})];
        let (base, seen) = serve(vec![(200, "text/event-stream", sse(&events))]);
        let cu = ComputerUse::new("gemini-4-neon");
        let call = ModelCall {
            messages: vec![msg("user", "go")],
            images: vec![],
        };
        let (chunks, result) = run(&cu, &format!("{base}/"), Some("k"), &call);
        result.unwrap();
        assert_eq!(chunks, ["click 1278 799\n"]);
        // A trailing "/" on the base URL is dropped.
        assert_eq!(
            seen.lock().unwrap()[0].path,
            "/v1beta/models/gemini-4-neon:streamGenerateContent?alt=sse"
        );
    }
}
