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

//! Allow-listed macOS Shortcuts runner (`/usr/bin/shortcuts run <name>`).
//!
//! Only Shortcut names explicitly listed in `<ToolData>/fastlane/settings.json`
//! may be executed, with zero shell interpolation, allow-listed minimal child
//! environment, isolated process group, bounded execution time, and redacted
//! capped output.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::providers::redact::{error_line, redact};

use super::mcp_client::{apply_clean_child_env, kill_process_group, set_new_process_group};

pub const DEFAULT_SHORTCUTS_BIN: &str = "/usr/bin/shortcuts";
const SHORTCUT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_OUTPUT_CHARS: usize = 4_000;
const MAX_PIPE_BYTES: u64 = 64 * 1024;

/// Validates a Shortcut name before putting it on an allow-list or invoking `shortcuts run`.
pub fn is_valid_shortcut_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && !trimmed.starts_with('-')
        && !trimmed.chars().any(|c| c.is_control())
}

/// Finds a case-insensitive exact match for `requested` inside `allowed`,
/// returning the canonical allow-listed Shortcut name.
pub fn match_allowed<'a>(requested: &str, allowed: &'a [String]) -> Option<&'a str> {
    let needle = requested.trim().trim_matches(['"', '\'', '“', '”']);
    if !is_valid_shortcut_name(needle) {
        return None;
    }
    allowed
        .iter()
        .map(String::as_str)
        .filter(|s| is_valid_shortcut_name(s))
        .find(|s| s.trim().eq_ignore_ascii_case(needle))
        .map(str::trim)
}

fn resolved_shortcuts_bin(override_bin: &str) -> String {
    #[cfg(test)]
    if !override_bin.trim().is_empty() {
        return override_bin.trim().to_string();
    }
    #[cfg(not(test))]
    let _ = override_bin;
    DEFAULT_SHORTCUTS_BIN.to_string()
}

/// Runs one allow-listed macOS Shortcut without shell interpolation.
pub async fn run_shortcut(
    shortcuts_bin: &str,
    canonical_name: &str,
    timeout: Option<Duration>,
) -> Result<String, String> {
    if !is_valid_shortcut_name(canonical_name) {
        return Err("invalid shortcut name".into());
    }
    let bin = resolved_shortcuts_bin(shortcuts_bin);
    let name = canonical_name.to_string();
    let limit = timeout.unwrap_or(SHORTCUT_TIMEOUT);

    tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new(&bin);
        cmd.arg("run")
            .arg(&name)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_clean_child_env(&mut cmd);
        set_new_process_group(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("could not run Shortcut \"{name}\": {e}"))?;
        let pid = child.id();
        let stdout_handle = child.stdout.take().map(|mut pipe| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.by_ref().take(MAX_PIPE_BYTES).read_to_end(&mut buf);
                buf
            })
        });
        let stderr_handle = child.stderr.take().map(|mut pipe| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.by_ref().take(MAX_PIPE_BYTES).read_to_end(&mut buf);
                buf
            })
        });

        let deadline = Instant::now() + limit;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        kill_process_group(pid);
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(format!("Shortcut \"{name}\" timed out"));
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => {
                    kill_process_group(pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("could not wait for Shortcut \"{name}\": {e}"));
                }
            }
        };

        let stdout_bytes = stdout_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        let stderr_bytes = stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        let stdout = redact(&String::from_utf8_lossy(&stdout_bytes), &[])
            .trim()
            .to_string();
        let stderr = error_line(&String::from_utf8_lossy(&stderr_bytes), &[], 400);
        if !status.success() {
            let detail = if stderr.is_empty() {
                format!("exit code {}", status.code().unwrap_or(-1))
            } else {
                stderr
            };
            return Err(format!("Shortcut \"{name}\" failed: {detail}"));
        }
        if stdout.is_empty() {
            Ok(format!("Ran Shortcut \"{name}\"."))
        } else {
            Ok(stdout.chars().take(MAX_OUTPUT_CHARS).collect())
        }
    })
    .await
    .map_err(|e| format!("Shortcut task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_list_matching_validates_names_and_strips_quotes() {
        let allowed = vec!["Morning Brief".to_string(), "Toggle Focus".to_string()];
        assert_eq!(
            match_allowed("morning brief", &allowed),
            Some("Morning Brief")
        );
        assert_eq!(
            match_allowed("\"Toggle Focus\"", &allowed),
            Some("Toggle Focus")
        );
        assert_eq!(match_allowed("Delete Everything", &allowed), None);
        assert_eq!(match_allowed("--flag-injection", &allowed), None);
        assert!(!is_valid_shortcut_name("-bad"));
        assert!(!is_valid_shortcut_name("line1\nline2"));
    }

    #[tokio::test]
    async fn run_shortcut_invokes_binary_with_exact_args_without_shell() {
        let out = run_shortcut("/bin/echo", "Morning Brief", Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(out, "run Morning Brief");
    }
}
