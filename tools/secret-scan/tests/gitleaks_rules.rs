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

//! The repo's .gitleaks.toml, run through the pinned gitleaks, catches GitHub
//! App installation tokens in both shapes: the old `ghs_` + 36 characters and
//! the stateless `ghs_<app id>_<JWT>` GitHub has issued since 2026-10-02.
//!
//! The fake tokens are assembled at run time, so no token-shaped literal sits
//! in this file for the repo's own secret scan to trip on.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Each scan gets its own directory, whatever its content.
static SCAN: AtomicUsize = AtomicUsize::new(0);

/// Deterministic filler from `alphabet`, so a failure reproduces exactly.
fn filler(n: usize, alphabet: &str, seed: u64) -> String {
    let a: Vec<char> = alphabet.chars().collect();
    let mut x = seed;
    (0..n)
        .map(|_| {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            a[((x >> 33) as usize) % a.len()]
        })
        .collect()
}

const ALNUM: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const B64URL: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The stateless shape, with the segment lengths of a token minted on
/// 2026-12-04 (383 characters): `ghs_` + 7-digit app id + `_` + JWT.
fn stateless_token() -> String {
    stateless_with_prefix("s")
}

/// The stateless shape with `gh` + `kind` + `_` in front.
fn stateless_with_prefix(kind: &str) -> String {
    // `{"alg":"RS256","typ":"JWT"}`, base64url: every JWT header starts `eyJ`.
    let header = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9";
    format!(
        "{}_{}_{}.{}.{}",
        ["gh", kind].concat(),
        "1234567",
        header,
        filler(247, B64URL, 1),
        filler(86, B64URL, 2)
    )
}

fn legacy_token() -> String {
    format!("{}_{}", ["gh", "s"].concat(), filler(36, ALNUM, 3))
}

/// The rule ids gitleaks reports for `content`, scanned as a plain file.
fn rules_hit(content: &str) -> Vec<String> {
    let (gitleaks, config) = secret_scan::locate_tools();
    assert!(
        Path::new(&gitleaks).exists(),
        "pinned gitleaks not in runfiles: {gitleaks:?}"
    );
    assert!(
        Path::new(&config).exists(),
        ".gitleaks.toml not in runfiles: {config:?}"
    );
    let dir = std::env::var("TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap();
    let dir = dir.join(format!("scan-{}", SCAN.fetch_add(1, Ordering::SeqCst)));
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("leak.txt"), content).unwrap();
    let report = dir.join("report.json");
    let out = Command::new(&gitleaks)
        .args([
            "dir",
            "--no-banner",
            "--redact",
            "--exit-code",
            "0",
            "--report-format",
            "json",
        ])
        .arg("--config")
        .arg(&config)
        .arg("--report-path")
        .arg(&report)
        .arg(&src)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "gitleaks failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let findings: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
    findings
        .iter()
        .map(|f| f["RuleID"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn a_stateless_installation_token_is_caught() {
    let token = stateless_token();
    assert_eq!(token.len(), 383, "fixture drifted from the measured shape");
    for line in [
        format!("GH_TOKEN={token}"),
        format!("export GH_TOKEN='{token}'"),
        format!("https://x-access-token:{token}@github.com/o/r.git"),
        format!("{{\"token\":\"{token}\",\"expires_at\":\"2026-12-04T21:00:00Z\"}}"),
    ] {
        let hits = rules_hit(&format!("{line}\n"));
        assert!(
            hits.iter().any(|r| r == "github-app-token-stateless"),
            "not caught in {:?}: {hits:?}",
            &line[..line.len().min(40)]
        );
    }
}

#[test]
fn a_legacy_installation_token_is_still_caught() {
    let hits = rules_hit(&format!("GH_TOKEN={}\n", legacy_token()));
    assert!(hits.iter().any(|r| r == "github-app-token"), "{hits:?}");
}

#[test]
fn a_stateless_token_is_caught_whatever_its_jwt_header_says() {
    for token in [
        stateless_token().replacen("_eyJhbGci", "_QUJDREVG", 1),
        // An app id longer than any GitHub issues.
        stateless_token().replacen("1234567", &"9".repeat(25), 1),
    ] {
        let hits = rules_hit(&format!("t={token}\n"));
        assert!(
            hits.iter().any(|r| r == "github-app-token-stateless"),
            "{hits:?}"
        );
    }
}

#[test]
fn every_github_prefix_in_the_stateless_shape_is_caught() {
    for kind in ["p", "o", "u", "s", "r"] {
        let hits = rules_hit(&format!("t={}\n", stateless_with_prefix(kind)));
        assert!(
            hits.iter().any(|r| r == "github-app-token-stateless"),
            "gh{kind}_: {hits:?}"
        );
    }
}

/// Near misses: the bare prefix, an app id with no JWT after it, a JWT-like
/// start with no `.` parts, and a prefix that is not GitHub's.
#[test]
fn near_misses_are_not_findings() {
    let token = stateless_token();
    let no_parts = token.split('.').next().unwrap().to_string();
    let other_prefix = token.replacen("ghs_", "ghx_", 1);
    let hits = rules_hit(&format!(
        "Installation tokens start with ghs_ and are now ghs_<app id>_<JWT>.\n\
         cat ghs_1234567_notajwt.txt\n\
         {no_parts}\n\
         {other_prefix}\n"
    ));
    assert!(hits.is_empty(), "{hits:?}");
}
