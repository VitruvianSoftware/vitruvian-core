// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Slice 4 Mac Input Fallback (`POST /v1/input/{pointer,text,key}`, `mousepad` /
//! `remotekeyboard`) and allow-listed Mac Commands (`GET /v1/commands`,
//! `POST /v1/commands/run`, `runcommand`).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};

use crate::exec::{run_act, run_argv, ExecRequest, ExecResult, DEFAULT_TIMEOUT_SEC};
use crate::http_util::{log_act, CancelToken, HttpRequest, HttpResponse};
use crate::pair::expand_home;
use crate::phone::{first_text_content, PhoneBridge, PHONE_TOOL_TIMEOUT};

pub const MAX_INPUT_TEXT_BYTES: usize = 4096;
pub const MAX_POINTER_DELTA: f64 = 4096.0;
pub const MAX_SCROLL_DELTA: f64 = 2000.0;
pub const MAX_PHONE_POINTER_COORD: i64 = 16384;
pub const MIN_PHONE_SWIPE_MS: i64 = 20;
pub const MAX_PHONE_SWIPE_MS: i64 = 10_000;

pub const ALLOWED_PHONE_SCREEN_KEYS: &[&str] = &[
    "back",
    "home",
    "recents",
    "notifications",
    "quick_settings",
    "lock",
];

pub const ALLOWED_PHONE_KEYBOARD_KEYS: &[&str] = &[
    "enter",
    "backspace",
    "forward_delete",
    "tab",
    "space",
    "escape",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
];

pub const ERR_ACCESSIBILITY_REQUIRED: &str =
    "Accessibility permission is required to inject pointer and keyboard input — open System Settings → Privacy & Security → Accessibility and enable vitruvian-remote-agent";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
    Middle,
}

impl PointerButton {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            "middle" => Ok(Self::Middle),
            other => Err(format!(
                "invalid button {other:?} (want left, right, or middle)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Middle => "middle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerAction {
    Down,
    Up,
    Click,
    DoubleClick,
}

impl PointerAction {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "down" => Ok(Self::Down),
            "up" => Ok(Self::Up),
            "click" => Ok(Self::Click),
            "double_click" => Ok(Self::DoubleClick),
            other => Err(format!(
                "invalid action {other:?} (want down, up, click, or double_click)"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PointerCommand {
    pub dx: f64,
    pub dy: f64,
    pub scroll_dx: f64,
    pub scroll_dy: f64,
    pub button: Option<PointerButton>,
    pub action: Option<PointerAction>,
}

fn opt_finite_number(obj: &JsonObject, key: &str, max_abs: f64) -> Result<Option<f64>, String> {
    let Some(val) = obj.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let num = val
        .as_f64()
        .ok_or_else(|| format!("{key} must be a number"))?;
    if !num.is_finite() {
        return Err(format!("{key} must be finite"));
    }
    Ok(Some(num.clamp(-max_abs, max_abs)))
}

pub fn parse_pointer_command(v: &JsonValue) -> Result<PointerCommand, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "invalid JSON object".to_string())?;
    let dx = opt_finite_number(obj, "dx", MAX_POINTER_DELTA)?;
    let dy = opt_finite_number(obj, "dy", MAX_POINTER_DELTA)?;
    let scroll_dx = opt_finite_number(obj, "scroll_dx", MAX_SCROLL_DELTA)?;
    let scroll_dy = opt_finite_number(obj, "scroll_dy", MAX_SCROLL_DELTA)?;

    let button = match obj.get("button") {
        Some(val) if !val.is_null() => {
            let s = val
                .as_str()
                .ok_or_else(|| "button must be a string".to_string())?;
            Some(PointerButton::parse(s)?)
        }
        _ => None,
    };
    let action = match obj.get("action") {
        Some(val) if !val.is_null() => {
            let s = val
                .as_str()
                .ok_or_else(|| "action must be a string".to_string())?;
            Some(PointerAction::parse(s)?)
        }
        _ => None,
    };

    if dx.is_none()
        && dy.is_none()
        && scroll_dx.is_none()
        && scroll_dy.is_none()
        && button.is_none()
        && action.is_none()
    {
        return Err(
            "pointer payload must include dx, dy, scroll_dx, scroll_dy, button, or action"
                .to_string(),
        );
    }

    let resolved_action = match (action, button) {
        (Some(act), _) => Some(act),
        (None, Some(_)) => Some(PointerAction::Click),
        (None, None) => None,
    };
    let resolved_button = match (button, resolved_action) {
        (Some(btn), _) => Some(btn),
        (None, Some(_)) => Some(PointerButton::Left),
        (None, None) => None,
    };

    Ok(PointerCommand {
        dx: dx.unwrap_or(0.0),
        dy: dy.unwrap_or(0.0),
        scroll_dx: scroll_dx.unwrap_or(0.0),
        scroll_dy: scroll_dy.unwrap_or(0.0),
        button: resolved_button,
        action: resolved_action,
    })
}

pub fn parse_text_command(v: &JsonValue) -> Result<String, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "invalid JSON object".to_string())?;
    let text = obj
        .get("text")
        .and_then(|val| val.as_str())
        .ok_or_else(|| "text is required".to_string())?;
    if text.is_empty() {
        return Err("text must not be empty".to_string());
    }
    if text.len() > MAX_INPUT_TEXT_BYTES {
        return Err(format!("text exceeds {MAX_INPUT_TEXT_BYTES} bytes"));
    }
    Ok(text.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyModifier {
    Cmd,
    Ctrl,
    Alt,
    Shift,
}

impl KeyModifier {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cmd" | "command" | "super" | "meta" => Ok(Self::Cmd),
            "ctrl" | "control" => Ok(Self::Ctrl),
            "alt" | "option" => Ok(Self::Alt),
            "shift" => Ok(Self::Shift),
            other => Err(format!(
                "unknown modifier {other:?} (want cmd, ctrl, alt, or shift)"
            )),
        }
    }

    pub fn cg_flag(self) -> u64 {
        match self {
            Self::Shift => 0x0002_0000, // kCGEventFlagMaskShift
            Self::Ctrl => 0x0004_0000,  // kCGEventFlagMaskControl
            Self::Alt => 0x0008_0000,   // kCGEventFlagMaskAlternate
            Self::Cmd => 0x0010_0000,   // kCGEventFlagMaskCommand
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyCommand {
    pub key: String,
    pub keycode: u16,
    pub modifiers: Vec<KeyModifier>,
}

pub fn map_named_key(raw: &str) -> Option<u16> {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "a" => Some(0x00),
        "s" => Some(0x01),
        "d" => Some(0x02),
        "f" => Some(0x03),
        "h" => Some(0x04),
        "g" => Some(0x05),
        "z" => Some(0x06),
        "x" => Some(0x07),
        "c" => Some(0x08),
        "v" => Some(0x09),
        "b" => Some(0x0B),
        "q" => Some(0x0C),
        "w" => Some(0x0D),
        "e" => Some(0x0E),
        "r" => Some(0x0F),
        "y" => Some(0x10),
        "t" => Some(0x11),
        "1" => Some(0x12),
        "2" => Some(0x13),
        "3" => Some(0x14),
        "4" => Some(0x15),
        "6" => Some(0x16),
        "5" => Some(0x17),
        "=" | "equal" => Some(0x18),
        "9" => Some(0x19),
        "7" => Some(0x1A),
        "-" | "minus" => Some(0x1B),
        "8" => Some(0x1C),
        "0" => Some(0x1D),
        "]" | "right_bracket" => Some(0x1E),
        "o" => Some(0x1F),
        "u" => Some(0x20),
        "[" | "left_bracket" => Some(0x21),
        "i" => Some(0x22),
        "p" => Some(0x23),
        "return" | "enter" => Some(0x24),
        "l" => Some(0x25),
        "j" => Some(0x26),
        "'" | "quote" => Some(0x27),
        "k" => Some(0x28),
        ";" | "semicolon" => Some(0x29),
        "\\" | "backslash" => Some(0x2A),
        "," | "comma" => Some(0x2B),
        "/" | "slash" => Some(0x2C),
        "n" => Some(0x2D),
        "m" => Some(0x2E),
        "." | "period" => Some(0x2F),
        "tab" => Some(0x30),
        "space" => Some(0x31),
        "`" | "grave" => Some(0x32),
        "backspace" | "delete" => Some(0x33),
        "escape" | "esc" => Some(0x35),
        "caps_lock" => Some(0x39),
        "f17" => Some(0x40),
        "f18" => Some(0x4F),
        "f19" => Some(0x50),
        "f20" => Some(0x5A),
        "f5" => Some(0x60),
        "f6" => Some(0x61),
        "f7" => Some(0x62),
        "f3" => Some(0x63),
        "f8" => Some(0x64),
        "f9" => Some(0x65),
        "f11" => Some(0x67),
        "f13" => Some(0x69),
        "f16" => Some(0x6A),
        "f14" => Some(0x6B),
        "f10" => Some(0x6D),
        "f12" => Some(0x6F),
        "f15" => Some(0x71),
        "home" => Some(0x73),
        "page_up" | "pageup" => Some(0x74),
        "forward_delete" | "del" => Some(0x75),
        "f4" => Some(0x76),
        "end" => Some(0x77),
        "f2" => Some(0x78),
        "page_down" | "pagedown" => Some(0x79),
        "f1" => Some(0x7A),
        "left" | "arrow_left" => Some(0x7B),
        "right" | "arrow_right" => Some(0x7C),
        "down" | "arrow_down" => Some(0x7D),
        "up" | "arrow_up" => Some(0x7E),
        _ => None,
    }
}

pub fn parse_key_command(v: &JsonValue) -> Result<KeyCommand, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "invalid JSON object".to_string())?;
    let raw_key = obj
        .get("key")
        .and_then(|val| val.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "key is required".to_string())?;
    let keycode = map_named_key(raw_key).ok_or_else(|| format!("unsupported key {raw_key:?}"))?;

    let mut modifiers = Vec::new();
    let mut seen = HashSet::new();
    if let Some(mods_val) = obj.get("modifiers") {
        if !mods_val.is_null() {
            let arr = mods_val
                .as_array()
                .ok_or_else(|| "modifiers must be an array".to_string())?;
            for item in arr {
                let s = item
                    .as_str()
                    .ok_or_else(|| "each modifier must be a string".to_string())?;
                let parsed = KeyModifier::parse(s)?;
                if seen.insert(parsed) {
                    modifiers.push(parsed);
                }
            }
        }
    }

    Ok(KeyCommand {
        key: raw_key.to_string(),
        keycode,
        modifiers,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputError {
    AccessibilityDenied(String),
    Unavailable(String),
    Failed(String),
}

impl InputError {
    pub fn into_http_response(self) -> HttpResponse {
        match self {
            Self::AccessibilityDenied(msg) | Self::Unavailable(msg) => {
                let mut m = JsonObject::new();
                m.push("available", JsonValue::Bool(false));
                m.push("reason", JsonValue::Str(msg.clone()));
                m.push("error", JsonValue::Str(msg));
                HttpResponse::json(503, &m.into_value())
            }
            Self::Failed(msg) => HttpResponse::json_error(500, &msg),
        }
    }
}

pub trait InputOps: Send + Sync {
    fn inject_pointer(&self, cmd: &PointerCommand) -> Result<(), InputError>;
    fn inject_text(&self, text: &str) -> Result<(), InputError>;
    fn inject_key(&self, cmd: &KeyCommand) -> Result<(), InputError>;
}

pub struct RealInputOps;

impl InputOps for RealInputOps {
    fn inject_pointer(&self, cmd: &PointerCommand) -> Result<(), InputError> {
        #[cfg(target_os = "macos")]
        {
            macos_cgevent::inject_pointer(cmd)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = cmd;
            Err(InputError::Unavailable(
                "Quartz CGEvent input requires macOS".to_string(),
            ))
        }
    }

    fn inject_text(&self, text: &str) -> Result<(), InputError> {
        #[cfg(target_os = "macos")]
        {
            macos_cgevent::inject_text(text)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = text;
            Err(InputError::Unavailable(
                "Quartz CGEvent input requires macOS".to_string(),
            ))
        }
    }

    fn inject_key(&self, cmd: &KeyCommand) -> Result<(), InputError> {
        #[cfg(target_os = "macos")]
        {
            macos_cgevent::inject_key(cmd)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = cmd;
            Err(InputError::Unavailable(
                "Quartz CGEvent input requires macOS".to_string(),
            ))
        }
    }
}

#[cfg(target_os = "macos")]
mod macos_cgevent {
    use super::{
        InputError, PointerAction, PointerButton, PointerCommand, ERR_ACCESSIBILITY_REQUIRED,
    };
    use std::ffi::c_void;
    use std::ptr;

    type CGEventRef = *mut c_void;
    type CGEventSourceRef = *const c_void;
    type CGDirectDisplayID = u32;

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    const K_CG_HID_EVENT_TAP: u32 = 0;
    const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
    const K_CG_MOUSE_BUTTON_RIGHT: u32 = 1;
    const K_CG_MOUSE_BUTTON_CENTER: u32 = 2;

    const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
    const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
    const K_CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
    const K_CG_EVENT_RIGHT_MOUSE_UP: u32 = 4;
    const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
    const K_CG_EVENT_OTHER_MOUSE_DOWN: u32 = 25;
    const K_CG_EVENT_OTHER_MOUSE_UP: u32 = 26;

    const K_CG_SCROLL_EVENT_UNIT_PIXEL: u32 = 0;
    const K_CG_MOUSE_EVENT_CLICK_STATE: u32 = 1;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGMainDisplayID() -> CGDirectDisplayID;
        fn CGDisplayBounds(display: CGDirectDisplayID) -> CGRect;
        fn CGEventCreate(source: CGEventSourceRef) -> CGEventRef;
        fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
        fn CGEventCreateMouseEvent(
            source: CGEventSourceRef,
            mouse_type: u32,
            mouse_cursor_position: CGPoint,
            mouse_button: u32,
        ) -> CGEventRef;
        fn CGEventCreateScrollWheelEvent(
            source: CGEventSourceRef,
            units: u32,
            wheel_count: u32,
            wheel1: i32,
            ...
        ) -> CGEventRef;
        fn CGEventCreateKeyboardEvent(
            source: CGEventSourceRef,
            virtual_key: u16,
            key_down: bool,
        ) -> CGEventRef;
        fn CGEventKeyboardSetUnicodeString(
            event: CGEventRef,
            string_length: usize,
            unicode_string: *const u16,
        );
        fn CGEventSetFlags(event: CGEventRef, flags: u64);
        fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
        fn CGEventPost(tap: u32, event: CGEventRef);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    fn require_accessibility() -> Result<(), InputError> {
        let trusted = unsafe { AXIsProcessTrusted() };
        if !trusted {
            return Err(InputError::AccessibilityDenied(
                ERR_ACCESSIBILITY_REQUIRED.to_string(),
            ));
        }
        Ok(())
    }

    fn current_cursor_point() -> CGPoint {
        unsafe {
            let ev = CGEventCreate(ptr::null());
            if ev.is_null() {
                return CGPoint { x: 0.0, y: 0.0 };
            }
            let pt = CGEventGetLocation(ev);
            CFRelease(ev as *const c_void);
            pt
        }
    }

    fn clamp_to_main_display(pt: CGPoint) -> CGPoint {
        unsafe {
            let bounds = CGDisplayBounds(CGMainDisplayID());
            if bounds.size.width <= 1.0 || bounds.size.height <= 1.0 {
                return pt;
            }
            let min_x = bounds.origin.x;
            let min_y = bounds.origin.y;
            let max_x = bounds.origin.x + bounds.size.width - 1.0;
            let max_y = bounds.origin.y + bounds.size.height - 1.0;
            CGPoint {
                x: pt.x.clamp(min_x, max_x),
                y: pt.y.clamp(min_y, max_y),
            }
        }
    }

    fn post_and_release(ev: CGEventRef) -> Result<(), InputError> {
        if ev.is_null() {
            return Err(InputError::Failed(
                "CGEvent creation returned null".to_string(),
            ));
        }
        unsafe {
            CGEventPost(K_CG_HID_EVENT_TAP, ev);
            CFRelease(ev as *const c_void);
        }
        Ok(())
    }

    fn button_codes(btn: PointerButton) -> (u32, u32, u32) {
        match btn {
            PointerButton::Left => (
                K_CG_MOUSE_BUTTON_LEFT,
                K_CG_EVENT_LEFT_MOUSE_DOWN,
                K_CG_EVENT_LEFT_MOUSE_UP,
            ),
            PointerButton::Right => (
                K_CG_MOUSE_BUTTON_RIGHT,
                K_CG_EVENT_RIGHT_MOUSE_DOWN,
                K_CG_EVENT_RIGHT_MOUSE_UP,
            ),
            PointerButton::Middle => (
                K_CG_MOUSE_BUTTON_CENTER,
                K_CG_EVENT_OTHER_MOUSE_DOWN,
                K_CG_EVENT_OTHER_MOUSE_UP,
            ),
        }
    }

    pub fn inject_pointer(cmd: &PointerCommand) -> Result<(), InputError> {
        require_accessibility()?;
        let mut pt = current_cursor_point();
        if cmd.dx != 0.0 || cmd.dy != 0.0 {
            pt = clamp_to_main_display(CGPoint {
                x: pt.x + cmd.dx,
                y: pt.y + cmd.dy,
            });
            let move_ev = unsafe {
                CGEventCreateMouseEvent(
                    ptr::null(),
                    K_CG_EVENT_MOUSE_MOVED,
                    pt,
                    K_CG_MOUSE_BUTTON_LEFT,
                )
            };
            post_and_release(move_ev)?;
        }

        if cmd.scroll_dx != 0.0 || cmd.scroll_dy != 0.0 {
            let wy = cmd.scroll_dy.round() as i32;
            let wx = cmd.scroll_dx.round() as i32;
            if wy != 0 || wx != 0 {
                let scroll_ev = unsafe {
                    CGEventCreateScrollWheelEvent(
                        ptr::null(),
                        K_CG_SCROLL_EVENT_UNIT_PIXEL,
                        2,
                        wy,
                        wx,
                    )
                };
                post_and_release(scroll_ev)?;
            }
        }

        if let (Some(btn), Some(act)) = (cmd.button, cmd.action) {
            let (cg_btn, down_type, up_type) = button_codes(btn);
            let post_mouse = |ev_type: u32, click_state: i64| -> Result<(), InputError> {
                let ev = unsafe { CGEventCreateMouseEvent(ptr::null(), ev_type, pt, cg_btn) };
                if ev.is_null() {
                    return Err(InputError::Failed(
                        "CGEventCreateMouseEvent returned null".to_string(),
                    ));
                }
                if click_state > 1 {
                    unsafe {
                        CGEventSetIntegerValueField(ev, K_CG_MOUSE_EVENT_CLICK_STATE, click_state);
                    }
                }
                post_and_release(ev)
            };
            match act {
                PointerAction::Down => post_mouse(down_type, 1)?,
                PointerAction::Up => post_mouse(up_type, 1)?,
                PointerAction::Click => {
                    post_mouse(down_type, 1)?;
                    post_mouse(up_type, 1)?;
                }
                PointerAction::DoubleClick => {
                    post_mouse(down_type, 1)?;
                    post_mouse(up_type, 1)?;
                    post_mouse(down_type, 2)?;
                    post_mouse(up_type, 2)?;
                }
            }
        }
        Ok(())
    }

    pub fn inject_text(text: &str) -> Result<(), InputError> {
        require_accessibility()?;
        let utf16: Vec<u16> = text.encode_utf16().collect();
        for chunk in utf16.chunks(20) {
            unsafe {
                let down = CGEventCreateKeyboardEvent(ptr::null(), 0, true);
                if down.is_null() {
                    return Err(InputError::Failed(
                        "CGEventCreateKeyboardEvent returned null".to_string(),
                    ));
                }
                CGEventKeyboardSetUnicodeString(down, chunk.len(), chunk.as_ptr());
                post_and_release(down)?;

                let up = CGEventCreateKeyboardEvent(ptr::null(), 0, false);
                if up.is_null() {
                    return Err(InputError::Failed(
                        "CGEventCreateKeyboardEvent returned null".to_string(),
                    ));
                }
                CGEventKeyboardSetUnicodeString(up, chunk.len(), chunk.as_ptr());
                post_and_release(up)?;
            }
        }
        Ok(())
    }

    pub fn inject_key(cmd: &super::KeyCommand) -> Result<(), InputError> {
        require_accessibility()?;
        let mut flags: u64 = 0;
        for m in &cmd.modifiers {
            flags |= m.cg_flag();
        }
        unsafe {
            let down = CGEventCreateKeyboardEvent(ptr::null(), cmd.keycode, true);
            if down.is_null() {
                return Err(InputError::Failed(
                    "CGEventCreateKeyboardEvent returned null".to_string(),
                ));
            }
            if flags != 0 {
                CGEventSetFlags(down, flags);
            }
            post_and_release(down)?;

            let up = CGEventCreateKeyboardEvent(ptr::null(), cmd.keycode, false);
            if up.is_null() {
                return Err(InputError::Failed(
                    "CGEventCreateKeyboardEvent returned null".to_string(),
                ));
            }
            if flags != 0 {
                CGEventSetFlags(up, flags);
            }
            post_and_release(up)?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Allow-listed Mac Commands (`GET /v1/commands`, `POST /v1/commands/run`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredCommand {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub command: String,
    pub cwd: String,
    pub timeout_seconds: i32,
}

impl ConfiguredCommand {
    pub fn to_public_json(&self) -> JsonValue {
        let mut m = JsonObject::new();
        m.push("id", JsonValue::Str(self.id.clone()));
        m.push("name", JsonValue::Str(self.name.clone()));
        m.push("description", JsonValue::Str(self.description.clone()));
        m.push("kind", JsonValue::Str(self.kind.clone()));
        m.into_value()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandsConfig {
    pub allowlist_only: bool,
    pub commands: Vec<ConfiguredCommand>,
}

fn is_valid_command_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn parse_command_entry(val: &JsonValue) -> Option<ConfiguredCommand> {
    let obj = val.as_object()?;
    let id = obj.get_str("id").trim().to_string();
    let name = obj.get_str("name").trim().to_string();
    let description = obj.get_str("description").trim().to_string();
    let kind_raw = obj.get_str("kind").trim().to_ascii_lowercase();
    let kind = if kind_raw.is_empty() {
        "shell".to_string()
    } else {
        kind_raw
    };
    if !matches!(
        kind.as_str(),
        "shell" | "applescript" | "shortcut" | "claude" | "claude_prompt"
    ) {
        return None;
    }
    let command = obj.get_str("command").trim().to_string();
    if !is_valid_command_id(&id) || command.is_empty() {
        return None;
    }
    let cwd = obj.get_str("cwd").trim().to_string();
    let timeout_seconds = obj.get_i32("timeout_seconds");
    let resolved_name = if name.is_empty() { id.clone() } else { name };
    Some(ConfiguredCommand {
        id,
        name: resolved_name,
        description,
        kind,
        command,
        cwd,
        timeout_seconds,
    })
}

pub fn parse_commands_config(raw: &str) -> Result<CommandsConfig, String> {
    let parsed = JsonValue::parse(raw).map_err(|e| format!("invalid commands.json: {e}"))?;
    let (allowlist_only, items) = match &parsed {
        JsonValue::Object(obj) => {
            let allowlist_only = obj.get_bool("allowlist_only");
            let arr = obj
                .get("commands")
                .and_then(|v| v.as_array())
                .map(|s| s.to_vec())
                .unwrap_or_default();
            (allowlist_only, arr)
        }
        JsonValue::Array(arr) => (false, arr.clone()),
        _ => return Err("commands.json must be a JSON object or array".to_string()),
    };
    let mut commands = Vec::new();
    let mut seen_ids = HashSet::new();
    for item in &items {
        if let Some(cmd) = parse_command_entry(item) {
            if seen_ids.insert(cmd.id.clone()) {
                commands.push(cmd);
            }
        }
    }
    Ok(CommandsConfig {
        allowlist_only,
        commands,
    })
}

pub trait CommandExecOps: Send + Sync {
    fn execute(&self, cmd: &ConfiguredCommand, cancel: &CancelToken) -> Result<ExecResult, String>;
}

pub struct RealCommandExecOps;

impl CommandExecOps for RealCommandExecOps {
    fn execute(&self, cmd: &ConfiguredCommand, cancel: &CancelToken) -> Result<ExecResult, String> {
        let cwd = if cmd.cwd.is_empty() {
            String::new()
        } else {
            expand_home(&cmd.cwd).to_string_lossy().into_owned()
        };
        let timeout_sec = if cmd.timeout_seconds > 0 {
            cmd.timeout_seconds
        } else {
            DEFAULT_TIMEOUT_SEC
        };
        match cmd.kind.as_str() {
            "shell" => run_act(
                &ExecRequest {
                    kind: "shell".to_string(),
                    command: cmd.command.clone(),
                    cwd,
                    timeout_seconds: timeout_sec,
                },
                cancel,
            ),
            "claude" | "claude_prompt" => run_act(
                &ExecRequest {
                    kind: "claude_prompt".to_string(),
                    command: cmd.command.clone(),
                    cwd,
                    timeout_seconds: timeout_sec,
                },
                cancel,
            ),
            "applescript" => {
                let argv = vec![
                    "/usr/bin/osascript".to_string(),
                    "-e".to_string(),
                    cmd.command.clone(),
                ];
                Ok(run_argv(
                    &argv,
                    Duration::from_secs(timeout_sec.clamp(1, 120) as u64),
                    cancel,
                ))
            }
            "shortcut" => {
                let argv = vec![
                    "/usr/bin/shortcuts".to_string(),
                    "run".to_string(),
                    cmd.command.clone(),
                ];
                Ok(run_argv(
                    &argv,
                    Duration::from_secs(timeout_sec.clamp(1, 120) as u64),
                    cancel,
                ))
            }
            other => Err(format!("unsupported command kind {other:?}")),
        }
    }
}

pub struct InputAndCommandsState {
    commands_path: PathBuf,
    input_ops: Arc<dyn InputOps>,
    exec_ops: Arc<dyn CommandExecOps>,
}

impl InputAndCommandsState {
    pub fn new(config_dir: &Path) -> Self {
        Self::with_ops(
            config_dir.join("commands.json"),
            Arc::new(RealInputOps),
            Arc::new(RealCommandExecOps),
        )
    }

    pub fn with_ops(
        commands_path: PathBuf,
        input_ops: Arc<dyn InputOps>,
        exec_ops: Arc<dyn CommandExecOps>,
    ) -> Self {
        Self {
            commands_path,
            input_ops,
            exec_ops,
        }
    }

    pub fn commands_path(&self) -> &Path {
        &self.commands_path
    }

    pub fn load_commands(&self) -> Result<CommandsConfig, String> {
        match fs::read_to_string(&self.commands_path) {
            Ok(raw) => parse_commands_config(&raw),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(CommandsConfig::default()),
            Err(e) => Err(format!("read {}: {e}", self.commands_path.display())),
        }
    }

    /// Returns `Ok(())` if `/v1/exec` is permitted for `(kind, command)`, or `Err(reason)` if
    /// `commands.json` has `allowlist_only: true` and `(kind, command)` is not listed.
    pub fn check_exec_allowed(&self, kind: &str, command: &str) -> Result<(), String> {
        let cfg = self.load_commands()?;
        if !cfg.allowlist_only {
            return Ok(());
        }
        let allowed = cfg
            .commands
            .iter()
            .any(|c| c.kind == kind && c.command == command);
        if allowed {
            Ok(())
        } else {
            Err("commands.json has allowlist_only=true; run a configured id via POST /v1/commands/run".to_string())
        }
    }

    pub fn run_command_by_id(
        &self,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<(ConfiguredCommand, ExecResult), (u16, String)> {
        let clean_id = id.trim();
        if clean_id.is_empty() {
            return Err((400, "id is required".to_string()));
        }
        let cfg = self.load_commands().map_err(|e| (500, e))?;
        let Some(cmd) = cfg.commands.into_iter().find(|c| c.id == clean_id) else {
            return Err((404, format!("unknown command id {clean_id:?}")));
        };
        let res = self.exec_ops.execute(&cmd, cancel).map_err(|e| (500, e))?;
        Ok((cmd, res))
    }

    pub fn handle_input_pointer(&self, req: &HttpRequest) -> HttpResponse {
        let v = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        let cmd = match parse_pointer_command(&v) {
            Ok(c) => c,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        if let Err(err) = self.input_ops.inject_pointer(&cmd) {
            return err.into_http_response();
        }
        log_act(
            "input-pointer",
            &format!(
                "dx={:.1} dy={:.1} btn={}",
                cmd.dx,
                cmd.dy,
                cmd.button.map(|b| b.as_str()).unwrap_or("none")
            ),
        );
        let mut m = JsonObject::new();
        m.push("ok", JsonValue::Bool(true));
        HttpResponse::json(200, &m.into_value())
    }

    pub fn handle_input_text(&self, req: &HttpRequest) -> HttpResponse {
        let v = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        let text = match parse_text_command(&v) {
            Ok(t) => t,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        if let Err(err) = self.input_ops.inject_text(&text) {
            return err.into_http_response();
        }
        log_act("input-text", &format!("{} bytes", text.len()));
        let mut m = JsonObject::new();
        m.push("ok", JsonValue::Bool(true));
        m.push("bytes", JsonValue::Int(text.len() as i64));
        HttpResponse::json(200, &m.into_value())
    }

    pub fn handle_input_key(&self, req: &HttpRequest) -> HttpResponse {
        let v = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        let cmd = match parse_key_command(&v) {
            Ok(k) => k,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        if let Err(err) = self.input_ops.inject_key(&cmd) {
            return err.into_http_response();
        }
        log_act(
            "input-key",
            &format!("{} (mods={})", cmd.key, cmd.modifiers.len()),
        );
        let mut m = JsonObject::new();
        m.push("ok", JsonValue::Bool(true));
        m.push("key", JsonValue::Str(cmd.key));
        HttpResponse::json(200, &m.into_value())
    }

    pub fn handle_commands_get(&self) -> HttpResponse {
        match self.load_commands() {
            Ok(cfg) => {
                let mut m = JsonObject::new();
                m.push(
                    "commands",
                    JsonValue::Array(
                        cfg.commands
                            .iter()
                            .map(ConfiguredCommand::to_public_json)
                            .collect(),
                    ),
                );
                m.push("allowlist_only", JsonValue::Bool(cfg.allowlist_only));
                m.push(
                    "config_path",
                    JsonValue::Str(self.commands_path.to_string_lossy().into_owned()),
                );
                HttpResponse::json(200, &m.into_value())
            }
            Err(e) => HttpResponse::json_error(500, &e),
        }
    }

    pub fn handle_commands_run(&self, req: &HttpRequest) -> HttpResponse {
        let v = match req.json() {
            Ok(v) => v,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        let id = v.get_str("id").trim().to_string();
        match self.run_command_by_id(&id, &req.cancel) {
            Ok((cmd, res)) => {
                log_act(
                    "command-run",
                    &format!("{} (exit={})", cmd.id, res.exit_code),
                );
                let mut out = match res.to_json_value() {
                    JsonValue::Object(map) => map,
                    _ => JsonObject::new(),
                };
                out.push("id", JsonValue::Str(cmd.id));
                out.push("name", JsonValue::Str(cmd.name));
                HttpResponse::json(200, &out.into_value())
            }
            Err((status, msg)) => HttpResponse::json_error(status, &msg),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneKeyboardCommand {
    pub text: Option<String>,
    pub key: Option<String>,
    pub clear: bool,
    pub device_id: Option<String>,
}

pub fn normalize_phone_keyboard_key(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let canonical = match trimmed.as_str() {
        "return" => "enter",
        "del" | "delete" => "backspace",
        "esc" => "escape",
        other => other,
    };
    if ALLOWED_PHONE_KEYBOARD_KEYS.contains(&canonical) {
        Ok(Some(canonical.to_string()))
    } else {
        Err(format!(
            "unsupported key {raw:?} (allowed: {})",
            ALLOWED_PHONE_KEYBOARD_KEYS.join(", ")
        ))
    }
}

pub fn parse_phone_keyboard_command(v: &JsonValue) -> Result<PhoneKeyboardCommand, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "invalid JSON object".to_string())?;
    let text = match obj.get("text") {
        Some(val) if !val.is_null() => {
            let s = val
                .as_str()
                .ok_or_else(|| "text must be a string".to_string())?;
            if s.len() > MAX_INPUT_TEXT_BYTES {
                return Err(format!("text exceeds {MAX_INPUT_TEXT_BYTES} bytes"));
            }
            if s.is_empty() {
                None
            } else {
                Some(s.to_string())
            }
        }
        _ => None,
    };
    let key = match obj.get("key") {
        Some(val) if !val.is_null() => {
            let s = val
                .as_str()
                .ok_or_else(|| "key must be a string".to_string())?;
            normalize_phone_keyboard_key(s)?
        }
        _ => None,
    };
    let clear = match obj.get("clear") {
        Some(val) if !val.is_null() => match val {
            JsonValue::Bool(b) => *b,
            _ => return Err("clear must be a boolean".to_string()),
        },
        _ => false,
    };
    let device_id = match obj.get("device_id") {
        Some(val) if !val.is_null() => {
            let s = val
                .as_str()
                .ok_or_else(|| "device_id must be a string".to_string())?;
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        _ => None,
    };
    if text.is_none() && key.is_none() && !clear {
        return Err("provide non-empty text, key, or clear=true".to_string());
    }
    Ok(PhoneKeyboardCommand {
        text,
        key,
        clear,
        device_id,
    })
}

pub fn handle_phone_keyboard(phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    let v = match req.json() {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let cmd = match parse_phone_keyboard_command(&v) {
        Ok(c) => c,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let text_bytes = cmd.text.as_ref().map(|t| t.len()).unwrap_or(0);
    let mut args = JsonObject::new();
    if let Some(t) = &cmd.text {
        args.push("text", JsonValue::Str(t.clone()));
    }
    if let Some(k) = &cmd.key {
        args.push("key", JsonValue::Str(k.clone()));
    }
    if cmd.clear {
        args.push("clear", JsonValue::Bool(true));
    }
    match phone.call_target(
        cmd.device_id.as_deref(),
        "phone.keyboard.input",
        args.into_value(),
        PHONE_TOOL_TIMEOUT,
    ) {
        Ok(res) => {
            let text = first_text_content(&res);
            if res.is_error {
                let msg = if text.is_empty() {
                    "phone keyboard input failed"
                } else {
                    &text
                };
                return HttpResponse::json_error(502, msg);
            }
            log_act(
                "phone-keyboard",
                &format!(
                    "bytes={} key={} clear={}",
                    text_bytes,
                    cmd.key.as_deref().unwrap_or("none"),
                    cmd.clear
                ),
            );
            let parsed = JsonValue::parse(&text).unwrap_or_else(|_| {
                let mut m = JsonObject::new();
                m.push("ok", JsonValue::Bool(true));
                m.push("bytes", JsonValue::Int(text_bytes as i64));
                if let Some(k) = &cmd.key {
                    m.push("key", JsonValue::Str(k.clone()));
                }
                if cmd.clear {
                    m.push("clear", JsonValue::Bool(true));
                }
                m.into_value()
            });
            HttpResponse::json(200, &parsed)
        }
        Err(e) if e == "phone not connected" => HttpResponse::json_error(503, &e),
        Err(e) => HttpResponse::json_error(502, &e),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhonePointerAction {
    Tap {
        x: i64,
        y: i64,
        long_press: bool,
    },
    Swipe {
        x1: i64,
        y1: i64,
        x2: i64,
        y2: i64,
        ms: Option<i64>,
    },
    Key(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhonePointerCommand {
    pub action: PhonePointerAction,
    pub device_id: Option<String>,
}

fn req_phone_coord(obj: &JsonObject, key: &str) -> Result<i64, String> {
    let val = obj
        .get(key)
        .and_then(|v| v.as_i64())
        .ok_or_else(|| format!("{key} must be an integer"))?;
    if !(0..=MAX_PHONE_POINTER_COORD).contains(&val) {
        return Err(format!("{key} must be in 0..={MAX_PHONE_POINTER_COORD}"));
    }
    Ok(val)
}

pub fn parse_phone_pointer_command(v: &JsonValue) -> Result<PhonePointerCommand, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "invalid JSON object".to_string())?;
    let device_id = match obj.get("device_id") {
        Some(val) if !val.is_null() => {
            let s = val
                .as_str()
                .ok_or_else(|| "device_id must be a string".to_string())?;
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        _ => None,
    };

    let explicit_action = match obj.get("action") {
        Some(val) if !val.is_null() => {
            let s = val
                .as_str()
                .ok_or_else(|| "action must be a string".to_string())?;
            Some(s.trim().to_ascii_lowercase())
        }
        _ => None,
    };

    if let Some(key_val) = obj.get("key").filter(|val| !val.is_null()) {
        let raw_key = key_val
            .as_str()
            .ok_or_else(|| "key must be a string".to_string())?;
        let canonical = raw_key.trim().to_ascii_lowercase();
        if !ALLOWED_PHONE_SCREEN_KEYS.contains(&canonical.as_str()) {
            return Err(format!(
                "unsupported key {raw_key:?} (allowed: {})",
                ALLOWED_PHONE_SCREEN_KEYS.join(", ")
            ));
        }
        if matches!(
            explicit_action.as_deref(),
            Some("tap") | Some("long_press") | Some("swipe")
        ) {
            return Err("key cannot be combined with tap/long_press/swipe action".to_string());
        }
        return Ok(PhonePointerCommand {
            action: PhonePointerAction::Key(canonical),
            device_id,
        });
    }

    let is_swipe = explicit_action.as_deref() == Some("swipe")
        || obj.get("x1").is_some_and(|x| !x.is_null())
        || obj.get("y1").is_some_and(|x| !x.is_null())
        || obj.get("x2").is_some_and(|x| !x.is_null())
        || obj.get("y2").is_some_and(|x| !x.is_null());

    if is_swipe {
        let x1 = req_phone_coord(obj, "x1")?;
        let y1 = req_phone_coord(obj, "y1")?;
        let x2 = req_phone_coord(obj, "x2")?;
        let y2 = req_phone_coord(obj, "y2")?;
        let ms = match obj.get("ms") {
            Some(val) if !val.is_null() => {
                let raw = val
                    .as_i64()
                    .ok_or_else(|| "ms must be an integer".to_string())?;
                Some(raw.clamp(MIN_PHONE_SWIPE_MS, MAX_PHONE_SWIPE_MS))
            }
            _ => None,
        };
        return Ok(PhonePointerCommand {
            action: PhonePointerAction::Swipe { x1, y1, x2, y2, ms },
            device_id,
        });
    }

    if explicit_action.as_deref() == Some("key") {
        return Err("key is required for action=key".to_string());
    }

    if obj.get("x").is_some_and(|v| !v.is_null())
        || obj.get("y").is_some_and(|v| !v.is_null())
        || matches!(explicit_action.as_deref(), Some("tap") | Some("long_press"))
    {
        let x = req_phone_coord(obj, "x")?;
        let y = req_phone_coord(obj, "y")?;
        let long_press_flag = match obj.get("long_press") {
            Some(JsonValue::Bool(b)) => *b,
            Some(JsonValue::Null) | None => false,
            _ => return Err("long_press must be a boolean".to_string()),
        };
        let long_press = long_press_flag || explicit_action.as_deref() == Some("long_press");
        return Ok(PhonePointerCommand {
            action: PhonePointerAction::Tap { x, y, long_press },
            device_id,
        });
    }

    Err("provide key, x/y tap coordinates, or x1/y1/x2/y2 swipe coordinates".to_string())
}

pub fn handle_phone_pointer(phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    let v = match req.json() {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let cmd = match parse_phone_pointer_command(&v) {
        Ok(c) => c,
        Err(e) => return HttpResponse::json_error(400, &e),
    };

    let (tool, args, summary) = match &cmd.action {
        PhonePointerAction::Key(k) => {
            let mut m = JsonObject::new();
            m.push("key", JsonValue::Str(k.clone()));
            ("screen.key", m.into_value(), format!("key={k}"))
        }
        PhonePointerAction::Tap { x, y, long_press } => {
            let mut m = JsonObject::new();
            m.push("x", JsonValue::Int(*x));
            m.push("y", JsonValue::Int(*y));
            let tool = if *long_press {
                "screen.long_press"
            } else {
                "screen.tap"
            };
            (tool, m.into_value(), format!("{tool} {x},{y}"))
        }
        PhonePointerAction::Swipe { x1, y1, x2, y2, ms } => {
            let mut m = JsonObject::new();
            m.push("x1", JsonValue::Int(*x1));
            m.push("y1", JsonValue::Int(*y1));
            m.push("x2", JsonValue::Int(*x2));
            m.push("y2", JsonValue::Int(*y2));
            if let Some(dur) = ms {
                m.push("ms", JsonValue::Int(*dur));
            }
            (
                "screen.swipe",
                m.into_value(),
                format!("swipe {x1},{y1}->{x2},{y2}"),
            )
        }
    };

    match phone.call_target(cmd.device_id.as_deref(), tool, args, PHONE_TOOL_TIMEOUT) {
        Ok(res) => {
            let text = first_text_content(&res);
            if res.is_error {
                let msg = if text.is_empty() {
                    "phone pointer action failed"
                } else {
                    &text
                };
                return HttpResponse::json_error(502, msg);
            }
            log_act("phone-pointer", &summary);
            let parsed = JsonValue::parse(&text).unwrap_or_else(|_| {
                let mut out = JsonObject::new();
                out.push("ok", JsonValue::Bool(true));
                out.push("tool", JsonValue::Str(tool.to_string()));
                out.into_value()
            });
            HttpResponse::json(200, &parsed)
        }
        Err(e) if e == "phone not connected" => HttpResponse::json_error(503, &e),
        Err(e) => HttpResponse::json_error(502, &e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct MockInputOps {
        deny_accessibility: bool,
        pointers: Mutex<Vec<PointerCommand>>,
        texts: Mutex<Vec<String>>,
        keys: Mutex<Vec<KeyCommand>>,
    }

    impl MockInputOps {
        fn new(deny_accessibility: bool) -> Self {
            Self {
                deny_accessibility,
                pointers: Mutex::new(Vec::new()),
                texts: Mutex::new(Vec::new()),
                keys: Mutex::new(Vec::new()),
            }
        }
    }

    impl InputOps for MockInputOps {
        fn inject_pointer(&self, cmd: &PointerCommand) -> Result<(), InputError> {
            if self.deny_accessibility {
                return Err(InputError::AccessibilityDenied(
                    ERR_ACCESSIBILITY_REQUIRED.to_string(),
                ));
            }
            self.pointers.lock().unwrap().push(cmd.clone());
            Ok(())
        }

        fn inject_text(&self, text: &str) -> Result<(), InputError> {
            if self.deny_accessibility {
                return Err(InputError::AccessibilityDenied(
                    ERR_ACCESSIBILITY_REQUIRED.to_string(),
                ));
            }
            self.texts.lock().unwrap().push(text.to_string());
            Ok(())
        }

        fn inject_key(&self, cmd: &KeyCommand) -> Result<(), InputError> {
            if self.deny_accessibility {
                return Err(InputError::AccessibilityDenied(
                    ERR_ACCESSIBILITY_REQUIRED.to_string(),
                ));
            }
            self.keys.lock().unwrap().push(cmd.clone());
            Ok(())
        }
    }

    struct MockExecOps {
        ran: Mutex<Vec<String>>,
    }

    impl MockExecOps {
        fn new() -> Self {
            Self {
                ran: Mutex::new(Vec::new()),
            }
        }
    }

    impl CommandExecOps for MockExecOps {
        fn execute(
            &self,
            cmd: &ConfiguredCommand,
            _cancel: &CancelToken,
        ) -> Result<ExecResult, String> {
            self.ran.lock().unwrap().push(cmd.id.clone());
            Ok(ExecResult {
                exit_code: 0,
                stdout: format!("ran {}", cmd.id),
                stderr: String::new(),
                duration_ms: 5,
                timed_out: false,
                truncated: false,
            })
        }
    }

    fn temp_commands_path(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("vr-s4-cmds-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir.join("commands.json")
    }

    #[test]
    fn test_pointer_payload_validation_and_clamping() {
        assert!(parse_pointer_command(&JsonValue::parse("{}").unwrap()).is_err());
        assert!(parse_pointer_command(&JsonValue::parse(r#"{"dx":"fast"}"#).unwrap()).is_err());
        assert!(
            parse_pointer_command(&JsonValue::parse(r#"{"button":"extra"}"#).unwrap()).is_err()
        );
        assert!(
            parse_pointer_command(&JsonValue::parse(r#"{"action":"triple"}"#).unwrap()).is_err()
        );

        let cmd = parse_pointer_command(
            &JsonValue::parse(
                r#"{"dx":99999,"dy":-50000,"scroll_dy":45,"button":"right","action":"double_click"}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(cmd.dx, MAX_POINTER_DELTA);
        assert_eq!(cmd.dy, -MAX_POINTER_DELTA);
        assert_eq!(cmd.scroll_dy, 45.0);
        assert_eq!(cmd.button, Some(PointerButton::Right));
        assert_eq!(cmd.action, Some(PointerAction::DoubleClick));

        // button alone defaults action to Click
        let btn_only =
            parse_pointer_command(&JsonValue::parse(r#"{"button":"middle"}"#).unwrap()).unwrap();
        assert_eq!(btn_only.button, Some(PointerButton::Middle));
        assert_eq!(btn_only.action, Some(PointerAction::Click));
    }

    #[test]
    fn test_text_and_key_validation_and_accessibility_503() {
        assert!(parse_text_command(&JsonValue::parse(r#"{"text":""}"#).unwrap()).is_err());
        let big = format!(r#"{{"text":"{}"}}"#, "a".repeat(MAX_INPUT_TEXT_BYTES + 1));
        assert!(parse_text_command(&JsonValue::parse(&big).unwrap()).is_err());
        assert_eq!(
            parse_text_command(&JsonValue::parse(r#"{"text":"café 🚀"}"#).unwrap()).unwrap(),
            "café 🚀"
        );

        assert!(parse_key_command(&JsonValue::parse(r#"{"key":"unknown_key"}"#).unwrap()).is_err());
        assert!(parse_key_command(
            &JsonValue::parse(r#"{"key":"space","modifiers":["hyper"]}"#).unwrap()
        )
        .is_err());
        let kc = parse_key_command(
            &JsonValue::parse(r#"{"key":"space","modifiers":["cmd","shift"]}"#).unwrap(),
        )
        .unwrap();
        assert_eq!(kc.keycode, 0x31);
        assert_eq!(kc.modifiers, vec![KeyModifier::Cmd, KeyModifier::Shift]);

        let denied = InputAndCommandsState::with_ops(
            temp_commands_path("denied"),
            Arc::new(MockInputOps::new(true)),
            Arc::new(MockExecOps::new()),
        );
        let resp = denied.handle_input_pointer(&HttpRequest::new_test(
            "POST",
            "/v1/input/pointer",
            r#"{"dx":12,"dy":-4}"#,
        ));
        assert_eq!(resp.status, 503);
        let json = resp.json_value().unwrap();
        assert_eq!(json.get_bool("available"), false);
        assert!(json.get_str("reason").contains("Accessibility"));

        let ok_ops = Arc::new(MockInputOps::new(false));
        let ok_state = InputAndCommandsState::with_ops(
            temp_commands_path("ok"),
            Arc::clone(&ok_ops) as Arc<dyn InputOps>,
            Arc::new(MockExecOps::new()),
        );
        assert_eq!(
            ok_state
                .handle_input_text(&HttpRequest::new_test(
                    "POST",
                    "/v1/input/text",
                    r#"{"text":"hello"}"#,
                ))
                .status,
            200
        );
        assert_eq!(ok_ops.texts.lock().unwrap().as_slice(), ["hello"]);
    }

    #[test]
    fn test_allowlisted_commands_never_run_arbitrary_commands() {
        let path = temp_commands_path("allowlist");
        fs::write(
            &path,
            r#"{
              "allowlist_only": true,
              "commands": [
                {
                  "id": "disk-free",
                  "name": "Disk Free",
                  "description": "Show filesystem usage",
                  "kind": "shell",
                  "command": "df -h"
                }
              ]
            }"#,
        )
        .unwrap();

        let exec_ops = Arc::new(MockExecOps::new());
        let state = InputAndCommandsState::with_ops(
            path.clone(),
            Arc::new(MockInputOps::new(false)),
            Arc::clone(&exec_ops) as Arc<dyn CommandExecOps>,
        );

        let list_resp = state.handle_commands_get();
        assert_eq!(list_resp.status, 200);
        let list_json = list_resp.json_value().unwrap();
        assert!(list_json.get_bool("allowlist_only"));
        let cmds = list_json.get("commands").unwrap().as_array().unwrap();
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].get_str("id"), "disk-free");

        // Unknown id returns 404, never executes.
        let unknown_resp = state.handle_commands_run(&HttpRequest::new_test(
            "POST",
            "/v1/commands/run",
            r#"{"id":"rm-rf"}"#,
        ));
        assert_eq!(unknown_resp.status, 404);

        // Allow-listed id runs cleanly.
        let run_resp = state.handle_commands_run(&HttpRequest::new_test(
            "POST",
            "/v1/commands/run",
            r#"{"id":"disk-free"}"#,
        ));
        assert_eq!(run_resp.status, 200);
        assert_eq!(
            run_resp.json_value().unwrap().get_str("stdout"),
            "ran disk-free"
        );
        assert_eq!(exec_ops.ran.lock().unwrap().as_slice(), ["disk-free"]);

        // allowlist_only blocks arbitrary /v1/exec commands.
        assert!(state.check_exec_allowed("shell", "whoami").is_err());
        assert!(state.check_exec_allowed("shell", "df -h").is_ok());

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn test_handle_phone_keyboard_validates_and_dispatches() {
        let bridge = Arc::new(PhoneBridge::new());

        // Validation errors return 400.
        for bad in [
            "{}",
            r#"{"text":""}"#,
            r#"{"text":"","key":"   ","clear":false}"#,
            r#"{"key":"f13"}"#,
            r#"{"clear":"yes"}"#,
        ] {
            let r = handle_phone_keyboard(
                &bridge,
                &HttpRequest::new_test("POST", "/v1/phone/keyboard", bad),
            );
            assert_eq!(r.status, 400, "bad payload {bad} gave {}", r.status);
        }
        let too_long = format!(r#"{{"text":"{}"}}"#, "a".repeat(MAX_INPUT_TEXT_BYTES + 1));
        assert_eq!(
            handle_phone_keyboard(
                &bridge,
                &HttpRequest::new_test("POST", "/v1/phone/keyboard", &too_long),
            )
            .status,
            400
        );

        // Disconnected phone returns 503.
        let disc = handle_phone_keyboard(
            &bridge,
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/keyboard",
                r#"{"text":"hi","key":"Return"}"#,
            ),
        );
        assert_eq!(disc.status, 503);

        // Connected phone receives normalized arguments & returns 200 JSON.
        let b_ok = Arc::new(PhoneBridge::new());
        b_ok.attach_fake_phone_for_test(|call| {
            assert_eq!(call.tool, "phone.keyboard.input");
            assert_eq!(call.arguments.get_str("text"), "hello phone");
            assert_eq!(call.arguments.get_str("key"), "enter");
            assert!(call.arguments.get_bool("clear"));
            (
                r#"{"ok":true,"mode":"ime_input_connection","bytes":11,"key":"enter","clear":true}"#
                    .to_string(),
                false,
            )
        });

        let ok = handle_phone_keyboard(
            &b_ok,
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/keyboard",
                r#"{"text":"hello phone","key":"Return","clear":true}"#,
            ),
        );
        assert_eq!(ok.status, 200);
        let ok_json = ok.json_value().unwrap();
        assert!(ok_json.get_bool("ok"));
        assert_eq!(ok_json.get_str("mode"), "ime_input_connection");
        assert_eq!(ok_json.get_i64("bytes"), 11);
        assert_eq!(ok_json.get_str("key"), "enter");

        // Phone tool error returns 502.
        let b_err = Arc::new(PhoneBridge::new());
        b_err.attach_fake_phone_for_test(|call| {
            assert_eq!(call.tool, "phone.keyboard.input");
            assert_eq!(call.arguments.get_str("key"), "escape");
            ("no focused text field".to_string(), true)
        });
        let err_resp = handle_phone_keyboard(
            &b_err,
            &HttpRequest::new_test("POST", "/v1/phone/keyboard", r#"{"key":"esc"}"#),
        );
        assert_eq!(err_resp.status, 502);
    }

    #[test]
    fn test_handle_phone_pointer_validates_and_dispatches() {
        let bridge = Arc::new(PhoneBridge::new());

        for bad in [
            "{}",
            r#"{"key":"power"}"#,
            r#"{"x":10}"#,
            r#"{"x":-1,"y":10}"#,
            r#"{"x1":1,"y1":2,"x2":3}"#,
            r#"{"action":"key"}"#,
            r#"{"action":"tap","key":"back"}"#,
        ] {
            let r = handle_phone_pointer(
                &bridge,
                &HttpRequest::new_test("POST", "/v1/phone/pointer", bad),
            );
            assert_eq!(r.status, 400, "bad payload {bad} gave {}", r.status);
        }

        let disc = handle_phone_pointer(
            &bridge,
            &HttpRequest::new_test("POST", "/v1/phone/pointer", r#"{"key":"back"}"#),
        );
        assert_eq!(disc.status, 503);

        let b_ok = Arc::new(PhoneBridge::new());
        let seen = Arc::new(Mutex::new(Vec::<(String, JsonValue)>::new()));
        let seen_c = Arc::clone(&seen);
        b_ok.attach_fake_phone_for_test(move |call| {
            seen_c
                .lock()
                .unwrap()
                .push((call.tool.clone(), call.arguments.clone()));
            match call.tool.as_str() {
                "screen.tap" => (r#"{"did":true}"#.to_string(), false),
                "screen.long_press" => (r#"{"did":true}"#.to_string(), false),
                "screen.swipe" => (r#"{"did":true}"#.to_string(), false),
                "screen.key" => (r#"{"pressed":"home"}"#.to_string(), false),
                _ => ("unexpected tool".to_string(), true),
            }
        });

        let tap_resp = handle_phone_pointer(
            &b_ok,
            &HttpRequest::new_test("POST", "/v1/phone/pointer", r#"{"x":120,"y":240}"#),
        );
        assert_eq!(tap_resp.status, 200);

        let lp_resp = handle_phone_pointer(
            &b_ok,
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/pointer",
                r#"{"x":300,"y":400,"long_press":true}"#,
            ),
        );
        assert_eq!(lp_resp.status, 200);

        let swipe_resp = handle_phone_pointer(
            &b_ok,
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/pointer",
                r#"{"x1":10,"y1":500,"x2":10,"y2":100,"ms":250}"#,
            ),
        );
        assert_eq!(swipe_resp.status, 200);

        let key_resp = handle_phone_pointer(
            &b_ok,
            &HttpRequest::new_test("POST", "/v1/phone/pointer", r#"{"key":"Home"}"#),
        );
        assert_eq!(key_resp.status, 200);

        let calls = seen.lock().unwrap();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[0].0, "screen.tap");
        assert_eq!(calls[0].1.get_i64("x"), 120);
        assert_eq!(calls[0].1.get_i64("y"), 240);
        assert_eq!(calls[1].0, "screen.long_press");
        assert_eq!(calls[2].0, "screen.swipe");
        assert_eq!(calls[2].1.get_i64("ms"), 250);
        assert_eq!(calls[3].0, "screen.key");
        assert_eq!(calls[3].1.get_str("key"), "home");

        let b_err = Arc::new(PhoneBridge::new());
        b_err.attach_fake_phone_for_test(|_| ("accessibility service off".to_string(), true));
        let err_resp = handle_phone_pointer(
            &b_err,
            &HttpRequest::new_test("POST", "/v1/phone/pointer", r#"{"key":"back"}"#),
        );
        assert_eq!(err_resp.status, 502);
    }
}
