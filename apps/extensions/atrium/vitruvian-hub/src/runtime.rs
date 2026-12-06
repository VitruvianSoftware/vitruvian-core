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

//! First-run Python 3.12 runtime provisioning via pinned `uv` and hash-locked
//! binary-only wheels inside `ToolData/dev.vitruvian.hub/runtime/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::sha256;

pub const PYTHON_VERSION: &str = "3.12";
pub const UV_VERSION: &str = "0.13.10";

#[allow(dead_code)]
pub const LOCK_ARM64: &str = include_str!("../python/requirements-arm64.lock");
#[allow(dead_code)]
pub const LOCK_X86_64: &str = include_str!("../python/requirements-x86_64.lock");

pub struct UvSpec {
    pub url: &'static str,
    pub sha256: &'static str,
    pub unpacked_dir: &'static str,
}

#[cfg(target_arch = "aarch64")]
pub fn uv_spec() -> UvSpec {
    UvSpec {
        url: "https://github.com/astral-sh/uv/releases/download/0.13.10/uv-aarch64-apple-darwin.tar.gz",
        sha256: "e419bf07533bdbf48795fc793601c834dd79db57a8c49ce8e25cfe3a8639958d",
        unpacked_dir: "uv-aarch64-apple-darwin",
    }
}

#[cfg(not(target_arch = "aarch64"))]
pub fn uv_spec() -> UvSpec {
    UvSpec {
        url: "https://github.com/astral-sh/uv/releases/download/0.13.10/uv-x86_64-apple-darwin.tar.gz",
        sha256: "153e03197588204c04fc4c81cc4bafbfa4280222a385e4ee36a87aeec0ae63b4",
        unpacked_dir: "uv-x86_64-apple-darwin",
    }
}

#[cfg(target_arch = "aarch64")]
pub fn embedded_lock() -> &'static str {
    LOCK_ARM64
}

#[cfg(not(target_arch = "aarch64"))]
pub fn embedded_lock() -> &'static str {
    LOCK_X86_64
}

#[derive(Clone, Debug)]
pub struct RuntimeLayout {
    pub root: PathBuf,
}

impl RuntimeLayout {
    pub fn new(data_folder: &Path) -> Self {
        Self {
            root: data_folder.join("runtime"),
        }
    }

    pub fn venv(&self) -> PathBuf {
        self.root.join("venv")
    }

    pub fn python(&self) -> PathBuf {
        self.venv().join("bin/python")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.root.join("requirements.lock")
    }

    pub fn installed_marker(&self) -> PathBuf {
        self.root.join("installed.sha256")
    }

    pub fn uv_folder(&self) -> PathBuf {
        self.root.join("uv")
    }

    pub fn downloaded_uv(&self) -> PathBuf {
        self.uv_folder().join(uv_spec().unpacked_dir).join("uv")
    }
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

pub fn uv_candidates(
    path_env: Option<&str>,
    home: Option<&Path>,
    layout: &RuntimeLayout,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(raw) = path_env {
        for dir in raw.split(':').filter(|s| !s.is_empty()) {
            out.push(PathBuf::from(dir).join("uv"));
        }
    }
    if let Some(h) = home {
        out.push(h.join(".local/bin/uv"));
    }
    out.push(PathBuf::from("/opt/homebrew/bin/uv"));
    out.push(layout.downloaded_uv());
    out
}

pub fn locate_uv(layout: &RuntimeLayout) -> Option<PathBuf> {
    let path_env = std::env::var("PATH").ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    uv_candidates(path_env.as_deref(), home.as_deref(), layout)
        .into_iter()
        .find(|p| is_executable(p))
}

fn fetch_pinned_uv(layout: &RuntimeLayout) -> Result<PathBuf, String> {
    let spec = uv_spec();
    let uv_dir = layout.uv_folder();
    let _ = fs::remove_dir_all(&uv_dir);
    fs::create_dir_all(&uv_dir).map_err(|e| format!("create uv folder: {e}"))?;
    let archive = uv_dir.join("uv.tar.gz");

    let status = Command::new("/usr/bin/curl")
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--max-time",
            "120",
            spec.url,
            "-o",
        ])
        .arg(&archive)
        .status()
        .map_err(|e| format!("launch curl for uv: {e}"))?;
    if !status.success() {
        let _ = fs::remove_file(&archive);
        return Err("failed to download uv (check network connection)".to_string());
    }

    let actual = sha256::file(&archive).map_err(|e| {
        let _ = fs::remove_file(&archive);
        e
    })?;
    if actual != spec.sha256 {
        let _ = fs::remove_file(&archive);
        return Err(format!(
            "uv archive SHA-256 mismatch (expected {}, got {actual})",
            spec.sha256
        ));
    }

    let tar_status = Command::new("/usr/bin/tar")
        .args(["-xzf"])
        .arg(&archive)
        .arg("-C")
        .arg(&uv_dir)
        .status()
        .map_err(|e| format!("unpack uv archive: {e}"))?;
    let _ = fs::remove_file(&archive);
    let bin = layout.downloaded_uv();
    if !tar_status.success() || !is_executable(&bin) {
        return Err("could not unpack uv binary".to_string());
    }
    Ok(bin)
}

pub fn lock_digest(lock_text: &str) -> Result<String, String> {
    sha256::bytes(lock_text.as_bytes())
}

pub fn is_provisioned(layout: &RuntimeLayout, lock_text: &str) -> bool {
    if !is_executable(&layout.python()) {
        return false;
    }
    let Ok(marker) = fs::read_to_string(layout.installed_marker()) else {
        return false;
    };
    lock_digest(lock_text).is_ok_and(|expected| marker.trim() == expected)
}

pub fn clear_runtime(layout: &RuntimeLayout) {
    let _ = fs::remove_file(layout.installed_marker());
    let _ = fs::remove_dir_all(layout.venv());
}

pub fn ensure_provisioned<F>(layout: &RuntimeLayout, mut progress: F) -> Result<PathBuf, String>
where
    F: FnMut(&str),
{
    let lock_text = embedded_lock();
    if is_provisioned(layout, lock_text) {
        return Ok(layout.python());
    }

    fs::create_dir_all(&layout.root).map_err(|e| format!("create runtime dir: {e}"))?;
    let _ = fs::remove_file(layout.installed_marker());

    let uv = match locate_uv(layout) {
        Some(path) => path,
        None => {
            progress(&format!("Downloading uv {UV_VERSION}…"));
            fetch_pinned_uv(layout)?
        }
    };

    fs::write(layout.lock_file(), lock_text)
        .map_err(|e| format!("write requirements.lock: {e}"))?;

    progress(&format!("Creating Python {PYTHON_VERSION} environment…"));
    let venv_out = Command::new(&uv)
        .args(["venv", "--python", PYTHON_VERSION, "--clear"])
        .arg(layout.venv())
        .output()
        .map_err(|e| format!("run uv venv: {e}"))?;
    if !venv_out.status.success() {
        let stderr = String::from_utf8_lossy(&venv_out.stderr);
        return Err(format!("uv venv failed: {}", stderr.trim()));
    }

    progress("Installing hash-locked DashHub dependencies…");
    let pip_out = Command::new(&uv)
        .args(["pip", "install", "--python"])
        .arg(layout.python())
        .args(["--require-hashes", "--only-binary", ":all:", "-r"])
        .arg(layout.lock_file())
        .output()
        .map_err(|e| format!("run uv pip install: {e}"))?;
    if !pip_out.status.success() {
        let stderr = String::from_utf8_lossy(&pip_out.stderr);
        return Err(format!("uv pip install failed: {}", stderr.trim()));
    }

    if !is_executable(&layout.python()) {
        return Err("Python interpreter missing after provisioning".to_string());
    }
    let digest = lock_digest(lock_text)?;
    fs::write(layout.installed_marker(), format!("{digest}\n"))
        .map_err(|e| format!("write installed marker: {e}"))?;
    Ok(layout.python())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_lockfiles_are_hash_locked_and_complete() {
        for (name, lock) in [("arm64", LOCK_ARM64), ("x86_64", LOCK_X86_64)] {
            assert!(!lock.trim().is_empty(), "{name} lockfile is empty");
            assert!(
                lock.contains("--hash=sha256:"),
                "{name} lockfile missing sha256 hashes"
            );
            for pkg in [
                "aiohttp==",
                "pychromecast==",
                "pillow==",
                "certifi==",
                "hidapi==",
            ] {
                assert!(lock.contains(pkg), "{name} lockfile missing {pkg}");
            }
        }
    }

    #[test]
    fn candidates_end_with_downloaded_uv() {
        let layout = RuntimeLayout::new(Path::new("/tmp/vhub-test"));
        let list = uv_candidates(
            Some("/usr/bin:/bin"),
            Some(Path::new("/Users/test")),
            &layout,
        );
        assert_eq!(list.first(), Some(&PathBuf::from("/usr/bin/uv")));
        assert!(list.contains(&PathBuf::from("/Users/test/.local/bin/uv")));
        assert!(list.contains(&PathBuf::from("/opt/homebrew/bin/uv")));
        assert_eq!(list.last(), Some(&layout.downloaded_uv()));
    }
}
