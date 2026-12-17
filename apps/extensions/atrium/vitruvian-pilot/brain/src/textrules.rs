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

//! The deny and agent rules for typed text (gate.py `text_rules`), with the
//! two parts the vendored gate crate does not have yet at this upstream
//! commit: a command continued over lines with a backslash
//! (`join_continuations`) and a command that starts another Freefall agent
//! (`starts_freefall_agent`). Checked on one `type` line, and on the whole
//! line typed before a Return (`safety::line_check`).

use std::sync::LazyLock;

use fancy_regex::Regex;
use freefall_gate::rules::LINE_BREAKS;
use freefall_gate::{Action, Platform, deny_text, normalize_for_deny, windows_deny_text};

/// LINE_BREAKS as a regex class body.
fn breaks() -> String {
    LINE_BREAKS
        .iter()
        .map(|c| format!("\\x{{{:x}}}", *c as u32))
        .collect()
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// A backslash before any character that types as Return continues the
/// command on the next line.
static CONTINUATION: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"\\[{}]", breaks())));
static CONTINUATION_CRLF: LazyLock<Regex> = LazyLock::new(|| re(r"\\\r\n"));

/// `join_continuations`: the text as the shell reads it after a backslash
/// before a line break: both gone, the lines joined with nothing between
/// them (`su\` Return `do` is `sudo`).
pub fn join_continuations(text: &str) -> String {
    let once = CONTINUATION_CRLF.replace_all(text, "");
    CONTINUATION.replace_all(&once, "").into_owned()
}

/// `_FREEFALL_AGENT`: a command that runs the Freefall CLI (`freefall run`,
/// `python -m freefall connect`, `uvx freefall mcp` ...).
static FREEFALL_AGENT: LazyLock<Regex> = LazyLock::new(|| {
    let b = breaks();
    re(&format!(
        concat!(
            r#"(?i)(?:\A|(?<=[\s;&|(`'"{b}]))"#,
            r#"(?:(?:[\w.~:%$-]*[\\/])*(?:python[\d.]*|py)(?:\.exe)?['"]?(?:\s+-[\w.]+)*\s+-m\s+(?:freefall|freefall)(?:\.cli)?"#,
            r#"|(?:(?:uvx|pipx\s+run|uv\s+(?:tool\s+)?run)\s+)?(?:['"][^'"{b}]*[\\/]|(?:[\w.~:%$-]*[\\/])*)(?:freefall|freefall)(?:-client)?(?:\.exe)?['"]?)"#,
            r#"\s+(?:run|serve|connect|mcp)\b"#
        ),
        b = b
    ))
});
/// Where the command ends: a separator or a line break.
static COMMAND_END: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"[;&|`){}]", breaks())));
/// Quoted text, whose separators do not end the command.
static QUOTED: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r#"'[^'{b}]*'|"[^"{b}]*""#, b = breaks())));
/// The flags that turn a new agent's checks off, and their prefixes.
static CHECKS_OFF: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)(?<!\S)(?:--y[\w-]*|--no-c[\w-]*|--confirmations(?:\s+|=)['"]?off\b|--confirm(?:\s+|=)['"]?yes\b)"#,
    )
});

/// `at_command_position`: whether a shell starts a new command at byte
/// `start`: the start of the text or of a line, or after ; & | $( (also
/// opening a subshell or backtick substitution there).
fn at_command_position(text: &str, start: usize) -> bool {
    let lead = |c: char| " \t'\"(`".contains(c) || freefall_pycompat::text::is_space(c);
    let mut j = start;
    while let Some(c) = text[..j].chars().next_back() {
        if !lead(c) {
            break;
        }
        j -= c.len_utf8();
    }
    let Some(prev) = text[..j].chars().next_back() else {
        return true;
    };
    if ";&|".contains(prev) || LINE_BREAKS.contains(&prev) {
        return true;
    }
    if prev == '$' && text[j..].starts_with('(') {
        return true;
    }
    text[j..start].chars().any(|c| LINE_BREAKS.contains(&c))
}

/// `starts_freefall_agent`: Deny when the text runs a Freefall agent with
/// its checks off, Confirm when it runs one at all, else None.
pub fn starts_freefall_agent(text: &str) -> Option<Action> {
    let mut found = None;
    let mut seen: Vec<String> = vec![];
    for v in [text.to_string(), normalize_for_deny(text)] {
        let t = CONTINUATION.replace_all(&v, "").into_owned();
        if seen.contains(&t) {
            continue;
        }
        seen.push(t.clone());
        // Separators inside quotes are blanked, one byte for one, so
        // positions in `masked` are positions in `t`.
        let masked = QUOTED
            .replace_all(&t, |c: &fancy_regex::Captures<'_, str>| {
                c[0].chars()
                    .map(|ch| if ";&|`)".contains(ch) { ' ' } else { ch })
                    .collect::<String>()
            })
            .into_owned();
        for m in FREEFALL_AGENT.find_iter(&t) {
            let Ok(m) = m else {
                // The engine gave up: treat it as a command that asks.
                return Some(Action::Confirm);
            };
            let end = match COMMAND_END.find_from_pos(&masked, m.end()) {
                Ok(Some(e)) => e.start(),
                _ => t.len(),
            };
            let args = &t[m.end()..end];
            if at_command_position(&t, m.start()) && CHECKS_OFF.is_match(args).unwrap_or(true) {
                return Some(Action::Deny);
            }
            found = Some(Action::Confirm);
        }
    }
    found
}

/// `text_rules`: Deny ("dangerous shell text", or an agent with its checks
/// off) or Confirm (another agent) for typed text, with the reason.
pub fn text_rules(platform: Platform, text: &str) -> Option<(Action, &'static str)> {
    let joined = join_continuations(text);
    if deny_text(&normalize_for_deny(text))
        || (joined != text && deny_text(&normalize_for_deny(&joined)))
        || (platform == Platform::Windows && windows_deny_text(text))
    {
        return Some((Action::Deny, "dangerous shell text"));
    }
    match starts_freefall_agent(text) {
        Some(Action::Deny) => Some((
            Action::Deny,
            "starts another Freefall agent with its checks off",
        )),
        Some(_) => Some((Action::Confirm, "starts another Freefall agent")),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuations_join_with_nothing_between() {
        let bs = '\\';
        assert_eq!(join_continuations(&format!("su{bs}\ndo ls")), "sudo ls");
        assert_eq!(join_continuations(&format!("su{bs}\r\ndo")), "sudo");
        assert_eq!(join_continuations("plain"), "plain");
    }

    #[test]
    fn command_position() {
        assert!(at_command_position("freefall run", 0));
        assert!(at_command_position("ls; freefall run", 4));
        assert!(at_command_position("$(freefall run", 2));
        assert!(!at_command_position("read about freefall run", 11));
    }
}
