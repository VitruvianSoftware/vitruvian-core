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
        ],
        Platform::Linux => vec![
            &["cmd"],
            &["cmd", "space"],
            &["cmd", "tab"],
            &["option", "tab"],
            &["option", "shift", "tab"],
            &["option", "f2"],
        ],
    }
}

/// `chord_keys`: the keys of a chord as compared: right-hand modifiers as
/// left, fn and globe dropped.
pub fn chord_keys(keys: &[String]) -> BTreeSet<String> {
    keys.iter()
        .map(|k| match k.strip_prefix("right") {
            Some(rest) if k != "right" => rest.to_string(),
            _ => k.clone(),
        })
        .filter(|k| k != "fn" && k != "globe")
        .collect()
}

fn press_keys(cmd: &Command) -> Option<BTreeSet<String>> {
    if cmd.verb != "press" {
        return None;
    }
    let keys: Vec<String> = cmd
        .args
        .get("keys")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|k| k.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    Some(chord_keys(&keys))
}

fn is_one_of(keys: &BTreeSet<String>, combos: &[&[&str]]) -> bool {
    combos.iter().any(|c| {
        let c: BTreeSet<String> = c.iter().map(|k| k.to_string()).collect();
        c == *keys
    })
}

/// `global_shortcut`: a `press` of a system-wide shortcut on this platform,
/// such as cmd+space on macOS or win or alt+tab on Windows.
pub fn global_shortcut(cmd: &Command, platform: Platform) -> bool {
    press_keys(cmd).is_some_and(|keys| is_one_of(&keys, &global_combos(platform)))
}

/// `private_drive_shortcut`: a `press` Private Drive refuses: a system-wide
/// shortcut, or on macOS a screenshot chord (cmd+shift+3/4/5, with or
/// without control).
pub fn private_drive_shortcut(cmd: &Command, platform: Platform) -> bool {
    if global_shortcut(cmd, platform) {
        return true;
    }
    if platform != Platform::Macos {
        return false;
    }
    let Some(keys) = press_keys(cmd) else {
        return false;
    };
    ["3", "4", "5"].iter().any(|k| {
        is_one_of(
            &keys,
            &[&["cmd", "shift", k], &["cmd", "shift", k, "control"]],
        )
    })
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

/// `recoverable`'s modes: a client refusal the planner may work around only
/// in Background and dry-run. In Drive the real pointer and keyboard are in
/// play, so every refusal stops the task.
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
        assert!(!private_drive_shortcut(
            &line("press cmd+shift+4"),
            Platform::Windows
        ));
    }
}
