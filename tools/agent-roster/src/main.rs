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

//! `bazel run //tools/agent-roster -- [--check|--write]` (see lib.rs).
//!
//! Outside Bazel (the weekly model-prices workflow builds it with plain
//! rustc), the workspace is the enclosing git checkout, else the current
//! directory.

use std::path::PathBuf;
use std::process::{Command, Stdio};

const USAGE: &str = "usage: agent-roster [--check|--write]\n\n\
  --check     Exit 1 if any generated subagent file is out of date (default)\n\
  --write     Regenerate the subagent files from .agents/roster/\n\
  -h, --help  Show this help text";

/// The repository to work on: `BUILD_WORKSPACE_DIRECTORY` under `bazel run`,
/// else `git rev-parse --show-toplevel`, else the current directory.
fn repo_root() -> Result<PathBuf, String> {
    match std::env::var("BUILD_WORKSPACE_DIRECTORY") {
        Ok(dir) if !dir.trim().is_empty() => return Ok(PathBuf::from(dir)),
        _ => {}
    }
    if let Ok(out) = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        let top = String::from_utf8_lossy(&out.stdout);
        let top = top.trim_end_matches('\n');
        if out.status.success() && !top.is_empty() {
            return Ok(PathBuf::from(top));
        }
    }
    std::env::current_dir().map_err(|e| format!("cannot determine the repository root: {e}"))
}

fn main() {
    let default_mode = match option_env!("AGENT_ROSTER_DEFAULT_MODE") {
        Some("write") => agent_roster::Mode::Write,
        _ => agent_roster::Mode::Check,
    };

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = match args.as_slice() {
        [] => default_mode,
        [flag] if flag == "-h" || flag == "--help" => {
            println!("{USAGE}");
            return;
        }
        [flag] if flag == "--check" => agent_roster::Mode::Check,
        [flag] if flag == "--write" => agent_roster::Mode::Write,
        _ => {
            eprintln!("usage: agent-roster [--check|--write]");
            std::process::exit(1);
        }
    };

    let workspace = match repo_root() {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    };

    let code = agent_roster::run_in_workspace(&workspace, mode);
    std::process::exit(code);
}
