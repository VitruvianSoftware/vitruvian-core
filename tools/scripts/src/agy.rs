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

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

fn is_executable(path: &str) -> bool {
    std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Reads one environment variable. [`run`] reads the process environment;
/// tests pass their own, because Rust runs a crate's tests as threads of one
/// process, which share a single environment.
type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Where a system-wide agy install lives, checked after $AGY_BIN and
/// ~/.local/bin and before PATH.
const SYSTEM_AGY: [&str; 2] = ["/opt/homebrew/bin/agy", "/usr/local/bin/agy"];

fn find_in_path(name: &str, path_var: &str) -> Option<String> {
    for dir in path_var.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = format!("{dir}/{name}");
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// The first executable agy: $AGY_BIN, ~/.local/bin/agy, each of `system`,
/// then PATH.
fn locate_agy(env: EnvLookup, system: &[&str]) -> Option<String> {
    let home = env("HOME").unwrap_or_default();
    let path_var = env("PATH").unwrap_or_default();

    let mut candidates: Vec<String> = vec![
        env("AGY_BIN").unwrap_or_default(),
        format!("{home}/.local/bin/agy"),
    ];
    candidates.extend(system.iter().map(|s| s.to_string()));
    candidates.push(find_in_path("agy", &path_var).unwrap_or_default());

    candidates
        .into_iter()
        .find(|c| !c.is_empty() && is_executable(c))
}

pub fn run(args: &[String]) -> i32 {
    let forward_args: Vec<&str> = args.iter().skip(1).map(|s| s.as_str()).collect();

    if let Some(candidate) = locate_agy(&|name| std::env::var(name).ok(), &SYSTEM_AGY) {
        use std::os::unix::process::CommandExt;
        let err = Command::new(&candidate).args(&forward_args).exec();
        eprintln!("exec failed: {err}");
        return 1;
    }

    eprintln!("agy (Antigravity CLI) is not installed.");
    eprintln!("Install it from https://antigravity.google, then run: agy install");
    127
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_executable_nonexistent() {
        assert!(!is_executable("/nonexistent/path/to/agy"));
    }

    #[test]
    fn test_find_in_path_nonexistent() {
        assert!(
            find_in_path("__nonexistent_tool_xyz__", "/nonexistent/a:/nonexistent/b").is_none()
        );
    }

    /// The lookup reads HOME, PATH and AGY_BIN from this stand-in, never from
    /// the process environment the other tests share. The system-wide
    /// locations are left out, so an agy installed on the machine running the
    /// tests cannot be found (or run).
    #[test]
    fn test_not_installed_finds_nothing() {
        let tmp = std::env::temp_dir().join(format!("agy_test_empty-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let dir = tmp.to_str().unwrap().to_string();
        let env = |name: &str| match name {
            "HOME" | "PATH" => Some(dir.clone()),
            _ => None,
        };

        assert_eq!(locate_agy(&env, &[]), None);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
