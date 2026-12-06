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

//! SHA-256 verification via the host `shasum` / `sha256sum` utility, avoiding
//! custom crypto implementations and extra Cargo dependencies.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const CANDIDATES: &[(&str, &[&str])] = &[
    ("/usr/bin/shasum", &["-a", "256"]),
    ("shasum", &["-a", "256"]),
    ("/usr/bin/sha256sum", &[]),
    ("sha256sum", &[]),
];

fn parse_digest(stdout: &[u8]) -> Option<String> {
    let token = std::str::from_utf8(stdout)
        .ok()?
        .split_whitespace()
        .next()?;
    if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

pub fn file(path: &Path) -> Result<String, String> {
    for (prog, args) in CANDIDATES {
        let Ok(out) = Command::new(prog).args(*args).arg(path).output() else {
            continue;
        };
        if out.status.success() {
            if let Some(hex) = parse_digest(&out.stdout) {
                return Ok(hex);
            }
        }
    }
    Err(format!(
        "could not compute SHA-256 of {} (no shasum or sha256sum)",
        path.display()
    ))
}

pub fn bytes(data: &[u8]) -> Result<String, String> {
    for (prog, args) in CANDIDATES {
        let Ok(mut child) = Command::new(prog)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            if stdin.write_all(data).is_err() {
                let _ = child.wait();
                continue;
            }
        }
        let Ok(out) = child.wait_with_output() else {
            continue;
        };
        if out.status.success() {
            if let Some(hex) = parse_digest(&out.stdout) {
                return Ok(hex);
            }
        }
    }
    Err("could not compute SHA-256 digest (no shasum or sha256sum)".to_string())
}

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nist_vectors() {
        assert_eq!(
            bytes(b"").unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            bytes(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn file_digest_matches_bytes_digest() {
        let path =
            std::env::temp_dir().join(format!("vhub-sha256-test-{}.bin", std::process::id()));
        std::fs::write(&path, b"vitruvian-hub").unwrap();
        let digest = file(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(digest, bytes(b"vitruvian-hub").unwrap());
    }
}
