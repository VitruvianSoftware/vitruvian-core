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

//! What each mode allows a line to do, as Freefall's `brain/loop.py` and
//! `server/dispatch.py` decide it: the system-wide shortcuts Background and
//! Private Drive refuse, the Windows Drive limit on one `type` line, and the
//! client refusals a planner may work around in which modes.

use std::collections::BTreeSet;

use freefall_lines::Command;
use serde_json::Value;

use crate::prompt::Platform;

/// macOS chords loginwindow handles even when posted to one app's process:
/// lock, log out, Force Quit, sleep, restart and shut down.
const SESSION_COMBOS_MACOS: &[&[&str]] = &[
    &["control", "cmd", "q"],
    &["cmd", "shift", "q"],
    &["cmd", "option", "shift", "q"],
    &["cmd", "option", "escape"],
    &["cmd", "option", "shift", "escape"],
];

/// Also handled by the system on macOS: the Dock, VoiceOver and the keyboard
/// focus keys (menu bar, Dock, status menus).
const SYSTEM_COMBOS_MACOS: &[&[&str]] = &[
    &["cmd", "option", "d"],
    &["cmd", "f5"],
    &["cmd", "option", "f5"],
    &["control", "f2"],
    &["control", "f3"],
    &["control", "f8"],
];

/// Shortcuts the system handles, not the app in front (`GLOBAL_COMBOS`).
/// Key names are the parsed ones: win and super are `cmd`, alt is `option`.
/// control+space is left out on purpose: in an editor it is the app's own.
fn global_combos(platform: Platform) -> Vec<&'static [&'static str]> {
    match platform {
        Platform::Macos => {
            let mut c: Vec<&'static [&'static str]> = vec![
                &["cmd", "space"],
                &["cmd", "option", "space"],
                &["cmd", "tab"],
                &["cmd", "shift", "tab"],
            ];
            c.extend_from_slice(SESSION_COMBOS_MACOS);
            c.extend_from_slice(SYSTEM_COMBOS_MACOS);
            c
        }
        Platform::Windows => vec![
            &["cmd"],
            &["cmd", "s"],
            &["cmd", "r"],
            &["cmd", "tab"],
            &["control", "escape"],
            &["option", "tab"],
            &["option", "shift", "tab"],
            &["cmd", "q"],
            &["cmd", "e"],
            &["cmd", "d"],
            &["cmd", "m"],
            &["cmd", "x"],
            &["cmd", "i"],
            &["cmd", "l"],
            &["cmd", "v"],
            &["cmd", "1"],
            &["cmd", "2"],
            &["cmd", "3"],
            &["cmd", "4"],
            &["cmd", "5"],
            &["cmd", "6"],
            &["cmd", "7"],
            &["cmd", "8"],
            &["cmd", "9"],
            &["option", "escape"],
        ],
        Platform::Linux => vec![
            &["cmd"],
            &["cmd", "space"],
            &["cmd", "tab"],
            &["cmd", "l"],
            &["cmd", "d"],
            &["option", "tab"],
            &["option", "shift", "tab"],
            &["option", "escape"],
            &["option", "f2"],
        ],
    }
}

/// `EXACT_COMBOS`: `GLOBAL_COMBOS` entries that match only the chord itself
/// (bare win/super, and cmd+space / cmd+option+space on macOS).
fn exact_combos(platform: Platform) -> &'static [&'static [&'static str]] {
    match platform {
        Platform::Macos => &[&["cmd", "space"], &["cmd", "option", "space"]],
        Platform::Windows => &[&["cmd"]],
        Platform::Linux => &[&["cmd"]],
    }
}

/// `SCREENSHOT_COMBOS`: screenshot and screen capture chords Private Drive refuses.
fn screenshot_combos(platform: Platform) -> &'static [&'static [&'static str]] {
    match platform {
        Platform::Macos => &[
            &["cmd", "shift", "3"],
            &["cmd", "shift", "4"],
            &["cmd", "shift", "5"],
        ],
        Platform::Windows => &[
            &["cmd", "shift", "s"],
            &["cmd", "g"],
            &["cmd", "option", "r"],
        ],
        Platform::Linux => &[],
    }
}

fn unside(k: &str) -> &str {
    match k.strip_prefix("right") {
        Some(rest) if k != "right" => rest,
        _ => k,
    }
}

/// `chord_keys`: the keys of a chord as compared: right-hand modifiers as
/// left, fn and globe dropped.
pub fn chord_keys(keys: &[String]) -> BTreeSet<String> {
    keys.iter()
        .map(|k| unside(k).to_string())
        .filter(|k| k != "fn" && k != "globe")
        .collect()
}

/// `shortcut_chords`: the chords `cmd` puts down with the keys already held
/// (by earlier `hold` lines, or reported down by the client).
pub fn shortcut_chords(cmd: &Command, held: &[&str]) -> Vec<BTreeSet<String>> {
    let down: Vec<String> = held
        .iter()
        .map(|k| unside(k).to_string())
        .filter(|k| k != "mouse")
        .collect();
    if cmd.verb == "press" {
        let mut keys: Vec<String> = cmd
            .args
            .get("keys")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|k| k.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        keys.extend(down);
        return vec![chord_keys(&keys)];
    }
    if cmd.verb == "hold" && cmd.args.get("key").and_then(Value::as_str) != Some("mouse") {
        let key = match cmd.args.get("key") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => "None".to_string(),
        };
        let mut keys = vec![key];
        keys.extend(down);
        return vec![chord_keys(&keys)];
    }
    if freefall_gate::rules::TEXT_VERBS.contains(&cmd.verb.as_str())
        && down
            .iter()
            .any(|k| freefall_gate::rules::CHORD_MODIFIERS.contains(&k.as_str()))
    {
        let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
        return text
            .chars()
            .map(|ch| {
                let mut keys = down.clone();
                let k = if ch == '\x1b' {
                    "escape".to_string()
                } else {
                    freefall_gate::rules::typed_key(ch)
                };
                keys.push(k);
                chord_keys(&keys)
            })
            .collect();
    }
    vec![]
}

fn as_set(combo: &[&str]) -> BTreeSet<String> {
    combo.iter().map(|k| (*k).to_string()).collect()
}

fn matches(keys: &BTreeSet<String>, combos: &[&[&str]], exact: &[&[&str]]) -> bool {
    combos.iter().any(|c| {
        let c_set = as_set(c);
        if exact.iter().any(|e| as_set(e) == c_set) {
            *keys == c_set
        } else {
            c_set.is_subset(keys)
        }
    })
}

/// `global_shortcut` with already-held keys: a line that puts down a
/// system-wide shortcut on this platform, alone or with held keys.
pub fn global_shortcut_held(cmd: &Command, platform: Platform, held: &[&str]) -> bool {
    let combos = global_combos(platform);
    let exact = exact_combos(platform);
    shortcut_chords(cmd, held)
        .iter()
        .any(|keys| matches(keys, &combos, exact))
}

/// `global_shortcut`: a `press` of a system-wide shortcut on this platform,
/// such as cmd+space on macOS or win or alt+tab on Windows.
pub fn global_shortcut(cmd: &Command, platform: Platform) -> bool {
    global_shortcut_held(cmd, platform, &[])
}

/// `private_drive_shortcut` with already-held keys: a line Private Drive
/// refuses (a system-wide shortcut or a screenshot chord).
pub fn private_drive_shortcut_held(cmd: &Command, platform: Platform, held: &[&str]) -> bool {
    if global_shortcut_held(cmd, platform, held) {
        return true;
    }
    let combos = screenshot_combos(platform);
    shortcut_chords(cmd, held)
        .iter()
        .any(|keys| matches(keys, combos, &[]))
}

/// `private_drive_shortcut`: a `press` Private Drive refuses: a system-wide
/// shortcut, or on macOS a screenshot chord (cmd+shift+3/4/5, with or
/// without control).
pub fn private_drive_shortcut(cmd: &Command, platform: Platform) -> bool {
    private_drive_shortcut_held(cmd, platform, &[])
}

/// `WINDOWS_DRIVE_TYPE_CHARS`: Windows Drive types one character per
/// SendInput call with a 15 ms pause, so a longer line would outlast the
/// 30 s the brain waits for a command.
pub const WINDOWS_DRIVE_TYPE_CHARS: usize = 1_000;

/// `type_too_long`: the refusal for a Windows Drive `type` line over
/// [`WINDOWS_DRIVE_TYPE_CHARS`] characters, else None.
pub fn type_too_long(cmd: &Command, mode: &str, platform: Platform) -> Option<String> {
    if cmd.verb != "type" || mode != "drive" || platform != Platform::Windows {
        return None;
    }
    let n = cmd
        .args
        .get("text")
        .and_then(Value::as_str)
        .map_or(0, |t| t.chars().count());
    if n <= WINDOWS_DRIVE_TYPE_CHARS {
        return None;
    }
    let max = WINDOWS_DRIVE_TYPE_CHARS;
    Some(format!(
        "type of {n} characters refused: Windows Drive types at most {max} characters in one type \
         line. Nothing was typed. Split the text into type lines of at most {max} characters each."
    ))
}

/// Client refusals the planner can work around (`dispatch.py` `RECOVERY_HINTS`).
pub const RECOVERY_HINTS: &[(&str, &str)] = &[
    (
        "no_target_app",
        "no app is receiving input yet. Write open \"App name\" for the app you need, or click inside one of its windows first; system-wide shortcuts such as Spotlight do not work here.",
    ),
    (
        "open_not_found",
        "no app or folder has that name on this computer. Use the exact app name, or do the job in an app that is already open.",
    ),
    (
        "off_target_app",
        "this session is limited to one app, so another app or a folder cannot be opened. Do the task inside the shared app, or tell the user with say what you need them to share.",
    ),
    (
        "background_web_click",
        "the page did not take that click: in this browser a Background click works only on a link, button, field or other element with a press action. Click one of those, use press #N or keys such as Tab and Return, or ask the user with say to switch to Drive mode.",
    ),
    (
        "element_disabled",
        "that element is disabled right now. Look at the screenshot for what must happen first.",
    ),
    (
        "off_target_element",
        "that element is not in the app you are working in. Use the elements listed this turn.",
    ),
    (
        "background_focus",
        "focusing that element would bring its app to the front, which Background mode never does. Click it by its position, or type into it with type #N; for a password field, click it, then type (type \"text\", not type #N); if it really needs focus, say so with say and ask the user to switch to Drive mode.",
    ),
    (
        "file_window_unreachable",
        "a file window (Open or Save) is open there and Background mode cannot click or type in it, so nothing was sent. Do the rest of the task without it if you can; otherwise ask the user with say to close or use that window, or to switch to Drive mode.",
    ),
    (
        "covered_by_window",
        "another app's window is over that place, so nothing was clicked. Use a listed element (press #N, type #N), which works behind other windows, or ask the user with say to move that window.",
    ),
    (
        "element_no_press",
        "that control has no press action, so nothing was pressed. Click it by its position, use another listed element that leads to the same place, or say so with say.",
    ),
    (
        "element_read_only",
        "that field cannot be written to, so nothing was typed. Look for another way to change it, or say so with say.",
    ),
    (
        "background_drag",
        "the mouse button cannot be held down in Background mode on Windows, so nothing was drawn, selected or moved. Use the listed elements, menus or single keys instead, or say so with say.",
    ),
];

/// Windows client `bad_command` refusals mapped to recovery codes (`dispatch.py`).
const WINDOWS_REFUSALS: &[(&str, &str)] = &[
    (
        "bad_command: element has no press action",
        "element_no_press",
    ),
    ("bad_command: the field is read-only", "element_read_only"),
    (
        "bad_command: could not read the current field value",
        "element_read_only",
    ),
    ("bad_command: no point for the click", "background_drag"),
];

/// Refusals Drive mode may recover from (`dispatch.py` `DRIVE_RECOVERABLE`).
pub const DRIVE_RECOVERABLE: &[&str] = &["open_not_found"];

/// Planner hints for Drive mode recoveries (`dispatch.py` `DRIVE_HINTS`).
pub const DRIVE_HINTS: &[(&str, &str)] = &[(
    "open_not_found",
    "no app or folder has that name on this computer. You get one more try: write open with the app's exact name if you know it (a spelling fix or its full name). Do not search the web, open a link or download anything instead. If it is not installed, tell the user with say and end with done.",
)];

/// `error_code`: the code of a client refusal (`"open_not_found: ..."` -> `"open_not_found"`).
pub fn error_code(error: &str) -> &str {
    for (text, code) in WINDOWS_REFUSALS {
        if error.starts_with(text) {
            return code;
        }
    }
    error.split(':').next().unwrap_or("").trim()
}

/// `RECOVERY_HINTS` lookup by refusal code.
pub fn recovery_hint(code: &str) -> Option<&'static str> {
    RECOVERY_HINTS
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, h)| *h)
}

/// `DRIVE_HINTS` lookup by refusal code (only for codes in [`DRIVE_RECOVERABLE`]).
pub fn drive_hint(code: &str) -> Option<&'static str> {
    if !DRIVE_RECOVERABLE.contains(&code) {
        return None;
    }
    DRIVE_HINTS
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, h)| *h)
}

/// `recoverable`: the planner hint for a client refusal in `mode`, else None.
pub fn recoverable(error: &str, mode: &str) -> Option<&'static str> {
    let code = error_code(error);
    if mode == "drive" {
        drive_hint(code)
    } else if may_recover(mode) {
        recovery_hint(code)
    } else {
        None
    }
}

/// `did_you_mean`: the client's one guess on a final miss (`open_not_found:
/// did_you_mean=Visual Studio Code`), sanitized and bounded to 80 chars.
pub fn did_you_mean(error: &str) -> Option<String> {
    if error_code(error) != "open_not_found" {
        return None;
    }
    let (_, guess) = error.split_once("did_you_mean=")?;
    let cleaned = guess
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|c| {
        matches!(
            c,
            '"' | '\'' | '\u{201c}' | '\u{201d}' | '\u{2018}' | '\u{2019}' | ' '
        )
    });
    let out: String = trimmed.chars().take(80).collect();
    (!out.is_empty()).then_some(out)
}

/// The planner's recovery hint for the client's guess (`""` without one).
pub fn guess_hint(guess: Option<&str>) -> String {
    match guess {
        Some(g) if !g.is_empty() => format!(
            " The app looked for a close match: did you mean \"{g}\"? If that is the app the user meant, write open \"{g}\"."
        ),
        _ => String::new(),
    }
}

/// `not_installed`: stop reason when a Drive `open` finds no app, even after recovery.
pub fn not_installed(name: &str, guess: Option<&str>) -> String {
    let trimmed = name.trim();
    let shown: String = if trimmed.is_empty() {
        "that app".to_string()
    } else {
        trimmed.chars().take(80).collect()
    };
    if let Some(g) = guess.filter(|g| !g.is_empty()) {
        return format!(
            "I could not find an app called \u{201c}{shown}\u{201d}; did you mean \u{201c}{g}\u{201d}? Vitruvian Pilot does not search the web or download apps for it."
        );
    }
    format!(
        "No app named \u{201c}{shown}\u{201d} is on this Mac. Vitruvian Pilot does not search the web or download apps for it."
    )
}

/// `DRIVE_NEEDS`: Background client refusals that trigger a one-time Drive ask.
pub fn drive_need(code: &str) -> Option<&'static str> {
    match code {
        "background_web_click" | "background_drag" => Some("pointer"),
        "background_focus" => Some("keys"),
        _ => None,
    }
}

pub const NO_EFFECT_ASKS: u32 = 2;
pub const DRIVE_ASK_TIMEOUT_S: u64 = 60;

pub fn drive_ask_summary(reason: &str) -> Option<&'static str> {
    match reason {
        "keys" => Some("This task needs control of your keyboard. Allow Drive for this task?"),
        "pointer" => Some("This task needs control of your mouse. Allow Drive for this task?"),
        _ => None,
    }
}

const DRIVE_YES: &[&str] = &[
    "yes",
    "yeah",
    "yep",
    "sure",
    "ok",
    "okay",
    "allow",
    "allow it",
    "yes please",
    "do it",
    "oui",
    "vas-y",
    "d'accord",
];
const DRIVE_NO: &[&str] = &[
    "no",
    "nope",
    "no thanks",
    "don't",
    "do not",
    "deny",
    "not now",
    "non",
];

/// `drive_answer`: a yes or a no to the open Drive ask, typed or spoken.
pub fn drive_answer(text: &str) -> Option<bool> {
    if text.chars().count() > 40 {
        return None;
    }
    let norm = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .trim_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '!' | '?' | ','))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if DRIVE_YES.contains(&norm.as_str()) {
        return Some(true);
    }
    if DRIVE_NO.contains(&norm.as_str()) {
        return Some(false);
    }
    None
}

/// The step left undone, in plain words, never the typed text.
pub fn drive_step(cmd: &Command) -> String {
    if cmd.verb == "press" || cmd.verb == "hold" {
        if let Some(keys) = cmd.args.get("keys").and_then(Value::as_array) {
            let joined: Vec<&str> = keys.iter().filter_map(Value::as_str).collect();
            if !joined.is_empty() {
                return format!("pressing {}", joined.join("+"));
            }
        }
        if let Some(k) = cmd
            .args
            .get("keys")
            .or_else(|| cmd.args.get("key"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            return format!("pressing {k}");
        }
        return "pressing keys".into();
    }
    match cmd.verb.as_str() {
        "type" => "typing",
        "drag" => "a drag",
        "open" => "opening an app",
        _ => "a click",
    }
    .into()
}

pub fn drive_refused(cmd: &Command, consent: bool) -> String {
    let step = drive_step(cmd);
    if !consent {
        format!(
            "This task needs Drive (control of your keyboard and mouse), and Drive is not allowed in Vitruvian Pilot on this computer. Left undone: {step} and the rest of the task."
        )
    } else {
        format!(
            "This task needs control of your keyboard and mouse (Drive), which was not allowed. Left undone: {step} and the rest of the task."
        )
    }
}

/// `recoverable`'s modes: a client refusal the planner may work around only
/// in Background and dry-run. In Drive the real pointer and keyboard are in
/// play, except [`DRIVE_RECOVERABLE`].
pub fn may_recover(mode: &str) -> bool {
    mode == "background" || mode == "dry-run"
}

/// `CLIPBOARD_NOTICE`: said once per task when `copy` replaced what the
/// user had copied (any mode but dry-run).
pub const CLIPBOARD_NOTICE: &str =
    "I copied a picture to your clipboard. It replaced what you had copied before.";

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Command {
        match freefall_lines::parse_line(text, Some(100), Some(100), 0, None, false) {
            Some(freefall_lines::Parsed::Command(c)) => c,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn right_hand_modifiers_count_as_left() {
        assert!(global_shortcut(
            &line("press rightcmd+space"),
            Platform::Macos
        ));
        assert!(!global_shortcut(&line("press cmd+c"), Platform::Macos));
        assert!(private_drive_shortcut(
            &line("press cmd+shift+4"),
            Platform::Macos
        ));
        assert!(private_drive_shortcut(
            &line("press cmd+shift+4"),
            Platform::Windows
        ));
        assert!(!private_drive_shortcut(
            &line("press cmd+shift+4"),
            Platform::Linux
        ));
    }
}
