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

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn env_path(var: &str) -> PathBuf {
    PathBuf::from(std::env::var(var).unwrap_or_else(|_| panic!("{var} must be set")))
}

fn copy_dir_deref(src: &Path, dst: &Path) -> (u64, u64) {
    fs::create_dir_all(dst).expect("create dest dir");
    let mut bytes = 0u64;
    let mut count = 0u64;
    for entry in fs::read_dir(src).expect("read source dir") {
        let entry = entry.expect("dir entry");
        let dest = dst.join(entry.file_name());
        let src_path = entry.path();
        let real = fs::canonicalize(&src_path).unwrap_or_else(|_| src_path.clone());
        let meta = fs::metadata(&real).expect("metadata");
        if meta.is_dir() {
            count += 1;
            let (b, c) = copy_dir_deref(&real, &dest);
            bytes += b;
            count += c;
        } else {
            count += 1;
            bytes += meta.len();
            fs::copy(&real, &dest).expect("copy file");
        }
    }
    (bytes, count)
}

fn setup_folder(name: &str) -> (PathBuf, u64, u64) {
    let built = env_path("TOOL_FOLDER");
    let tmp_base = std::env::var("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let scratch = tmp_base.join(format!("scratch-{name}-{}", std::process::id()));
    let folder = scratch.join("vitruvian-pilot");
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("clean old folder");
    }
    let (bytes, count) = copy_dir_deref(&built, &folder);
    let tool = folder.join("bin/tool");
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).expect("chmod bin/tool");
    let brain = folder.join("bin/pilot-brain");
    fs::set_permissions(&brain, fs::Permissions::from_mode(0o755)).expect("chmod bin/pilot-brain");
    (folder, bytes, count)
}

#[test]
fn test_folder_structure_and_limits() {
    let (folder, bytes, count) = setup_folder("limits");
    let tool = folder.join("bin/tool");
    let meta = fs::metadata(&tool).expect("bin/tool exists");
    assert!(
        meta.permissions().mode() & 0o111 != 0,
        "bin/tool must be executable"
    );
    let brain = folder.join("bin/pilot-brain");
    let brain_meta = fs::metadata(&brain).expect("bin/pilot-brain exists");
    assert!(
        brain_meta.permissions().mode() & 0o111 != 0,
        "bin/pilot-brain must be executable"
    );
    assert!(folder.join("vitruvian-tool.json").is_file());
    assert!(folder.join("LICENSE").is_file());
    assert!(folder.join("THIRD_PARTY_NOTICES.md").is_file());
    assert!(folder.join("upstream/LICENSE").is_file());
    // The wire contract the Rust brain will be held to ships with the tool.
    assert!(folder
        .join("upstream/protocol/freefall-protocol.v1.json")
        .is_file());
    // Upstream's Swift is compiled into bin/tool, not shipped as source.
    assert!(!folder.join("upstream/app").exists());
    assert!(
        bytes < 256 * 1_048_576,
        "folder exceeds Atrium 256 MiB limit: {bytes} bytes"
    );
    assert!(
        count < 10_000,
        "folder exceeds Atrium 10,000 item limit: {count} items"
    );
}

#[test]
fn test_vitruvian_tool_validate_and_conformance() {
    let (folder, _, _) = setup_folder("conformance");

    let validate_bin = env_path("VALIDATE_BIN");
    let val_out = Command::new(&validate_bin)
        .arg("validate")
        .arg(&folder)
        .output()
        .expect("run vitruvian-tool validate");
    assert!(
        val_out.status.success(),
        "vitruvian-tool validate failed:\n{}\n{}",
        String::from_utf8_lossy(&val_out.stdout),
        String::from_utf8_lossy(&val_out.stderr),
    );

    let conformance_bin = env_path("CONFORMANCE_BIN");
    let conf_out = Command::new(&conformance_bin)
        .arg(&folder)
        .env("VITRUVIAN_PILOT_DRY_RUN", "1")
        .output()
        .expect("run conformance binary");
    assert!(
        conf_out.status.success(),
        "conformance failed:\n{}\n{}",
        String::from_utf8_lossy(&conf_out.stdout),
        String::from_utf8_lossy(&conf_out.stderr),
    );
}
