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

//! `bazel run //apps/suites/vitruvian-relay/connector/scripts:install [-- --unsigned] [-- --node /path/to/node]`
//! and `bazel run //apps/suites/vitruvian-relay/connector/scripts:uninstall`.
//! One source for both: the `uninstall` target sets `VRELAY_SCRIPT`.
//!
//! The same `install` binary is in every release tarball, where it needs no
//! Bazel: `install --from vrelay-<version>` installs that release (its
//! binaries are already signed; see `vrelay_install::verify_prebuilt`) and
//! `install --uninstall` removes vrelay.

use std::path::PathBuf;

use vitruvian_relay_connector::bridge::dc_home;
use vitruvian_relay_connector::Result;
use vrelay_install::{install, payload, resolve_node, uninstall, Inputs, Install, Timing, Tools};

const SCRIPT: &str = match option_env!("VRELAY_SCRIPT") {
    Some(s) => s,
    None => "install",
};
const USAGE: &str = "usage: bazel run //apps/suites/vitruvian-relay/connector/scripts:install \
                     [-- [--unsigned] [--node /absolute/path/to/node]]\n       \
                     install --from <unpacked release folder> [--node /absolute/path/to/node]\n       \
                     install --verify-payload <unpacked release folder>\n       \
                     install --uninstall";

/// vrelay's state folder as `vrelay` itself sees it (`VRELAY_HOME`, else under
/// this home): the lock `vrelay update` holds is in it.
fn state_dir(home: &std::path::Path) -> PathBuf {
    vitruvian_relay_connector::config::Config::from_lookup(|k| {
        if k == "HOME" {
            Some(home.to_string_lossy().into_owned())
        } else {
            std::env::var(k).ok()
        }
    })
    .dir
}

/// The person running it, never root: a LaunchAgent is per user.
fn uid() -> Result<u32> {
    if !cfg!(target_os = "macos") {
        return Err("vrelay installs only on macOS".into());
    }
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    if uid == 0 {
        return Err("do not run this as root: vrelay is a per-user LaunchAgent".into());
    }
    Ok(uid)
}

fn run_install(args: &[String]) -> Result<()> {
    let mut unsigned = false;
    let mut node = None;
    let mut from = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--unsigned" => unsigned = true,
            "--node" => node = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            "--from" => from = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            // Only the check `--from` starts with; nothing is installed.
            "--verify-payload" if args.len() == 2 => {
                let dir = PathBuf::from(it.next().ok_or(USAGE)?);
                payload::verify_with_baked(&dir)?;
                println!(
                    "{}: the payload is what this installer was built with",
                    dir.display()
                );
                return Ok(());
            }
            "--uninstall" if args.len() == 1 => return run_uninstall(&[]),
            _ => return Err(USAGE.into()),
        }
    }
    if from.is_some() && unsigned {
        return Err(format!(
            "--from and --unsigned cannot go together: a release is installed only with the \
             Developer ID signature it was built with.\n{USAGE}"
        ));
    }
    let uid = uid()?;
    let home = dc_home(std::env::var_os("HOME"))?;
    let inputs = match &from {
        Some(dir) => Inputs::from_release_dir(dir)?,
        None => {
            let mut runfiles = Vec::new();
            if let Some(d) = std::env::var_os("RUNFILES_DIR") {
                runfiles.push(PathBuf::from(d));
            }
            if let Ok(exe) = std::env::current_exe() {
                let mut d = exe.into_os_string();
                d.push(".runfiles");
                runfiles.push(PathBuf::from(d));
            }
            Inputs::from_runfiles(&runfiles)?
        }
    };
    // Under `bazel run`, the checkout: a node from in there would not last.
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY").map(PathBuf::from);
    let path = std::env::var("PATH").ok();
    let node = resolve_node(node.as_deref(), path.as_deref(), workspace.as_deref())?;
    let state_dir = state_dir(&home);
    install(
        &Install {
            home,
            state_dir,
            uid,
            inputs,
            tools: Tools::system(),
            node,
            unsigned,
            from_release: from.is_some(),
            payload: match payload::baked() {
                Ok(p) => p,
                // A damaged slot only matters to an install that needs it.
                Err(e) if from.is_some() => return Err(e),
                Err(_) => None,
            },
            // `vrelay update` runs this, from its own LaunchAgent.
            updating: std::env::var_os(vrelay_install::UPDATING_ENV).is_some_and(|v| v == "1"),
            workspace,
            timing: Timing::default(),
        },
        &mut std::io::stdout(),
    )
}

fn run_uninstall(args: &[String]) -> Result<()> {
    if !args.is_empty() {
        return Err(
            "usage: bazel run //apps/suites/vitruvian-relay/connector/scripts:uninstall".into(),
        );
    }
    let uid = uid()?;
    let home = dc_home(std::env::var_os("HOME"))?;
    let state_dir = state_dir(&home);
    uninstall(
        &home,
        &state_dir,
        uid,
        &Tools::system(),
        &mut std::io::stdout(),
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match SCRIPT {
        "uninstall" => run_uninstall(&args),
        _ => run_install(&args),
    };
    if let Err(e) = result {
        eprintln!("vrelay {SCRIPT}: {e}");
        std::process::exit(1);
    }
}
