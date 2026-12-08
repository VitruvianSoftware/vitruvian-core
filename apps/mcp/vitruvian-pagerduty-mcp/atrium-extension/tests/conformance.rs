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

//! Runs the SDK's conformance script on the built extension folder. The
//! script plays the app's side of the protocol to the real program. The
//! program finds no `pdctl` (its search is pointed at nothing), so this
//! also proves the extension stands up, and answers every check, without
//! one.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The file Bazel's `$(rootpath ...)` names, from the test's runfiles.
fn runfile(relative: &str) -> PathBuf {
    let direct = PathBuf::from(relative);
    if direct.exists() {
        return fs::canonicalize(direct).expect("cannot resolve runfile");
    }
    for var in ["RUNFILES_DIR", "TEST_SRCDIR"] {
        if let Ok(base) = env::var(var) {
            for candidate in [
                Path::new(&base).join("_main").join(relative),
                Path::new(&base).join(relative),
            ] {
                if candidate.exists() {
                    return candidate;
                }
            }
        }
    }
    panic!("runfile {relative:?} not found");
}

#[test]
fn built_folder_passes_conformance() {
    let manifest = runfile(&env::var("MANIFEST_PATH").expect("MANIFEST_PATH is not set"));
    let conformance = runfile(&env::var("CONFORMANCE_BIN").expect("CONFORMANCE_BIN is not set"));
    let built = manifest.parent().expect("the manifest has no folder");
    let tool = fs::canonicalize(built.join("bin/tool")).expect("the built folder has no bin/tool");

    let scratch = PathBuf::from(env::var("TEST_TMPDIR").unwrap_or_else(|_| "/tmp".into()))
        .join(format!("pagerduty-conformance-{}", std::process::id()));
    let folder = scratch.join("vitruvian-pagerduty");
    let home = scratch.join("home");
    fs::create_dir_all(folder.join("bin")).expect("cannot make the scratch folder");
    fs::create_dir_all(&home).expect("cannot make the scratch home");
    fs::copy(&manifest, folder.join("vitruvian-tool.json")).expect("cannot copy the manifest");
    fs::copy(&tool, folder.join("bin/tool")).expect("cannot copy the program");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(folder.join("bin/tool"), fs::Permissions::from_mode(0o755))
            .expect("cannot make the program executable");
    }

    let output = Command::new(&conformance)
        .arg(&folder)
        .env("HOME", &home)
        .env("PAGERDUTY_MCP_HOME", home.join("pagerduty-mcp"))
        .env("PDCTL_BIN", scratch.join("no-such-pdctl"))
        .output()
        .expect("cannot run the conformance script");
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    println!("{said}");
    assert!(output.status.success(), "conformance failed:\n{said}");
    assert!(!said.contains("NOT OK"), "conformance failed:\n{said}");
}
