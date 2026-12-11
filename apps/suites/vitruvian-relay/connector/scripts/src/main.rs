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
//!
//! Everything but this process's own environment, user and tools is in
//! `vrelay_install::run_install`, where the tests run it against fakes.

use vitruvian_relay_connector::Result;
use vrelay_install::{payload, run_install, run_uninstall, Entry, Timing, Tools};

const SCRIPT: &str = match option_env!("VRELAY_SCRIPT") {
    Some(s) => s,
    None => "install",
};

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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env = |k: &str| std::env::var_os(k);
    let entry = Entry {
        env: &env,
        uid: &uid,
        exe: std::env::current_exe().ok(),
        tools: Tools::system(),
        payload: payload::baked(),
        timing: Timing::default(),
    };
    let mut out = std::io::stdout();
    let result = match SCRIPT {
        "uninstall" => run_uninstall(&args, &entry, &mut out),
        _ => run_install(&args, &entry, &mut out),
    };
    if let Err(e) = result {
        eprintln!("vrelay {SCRIPT}: {e}");
        std::process::exit(1);
    }
}
