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

//! Holds `version.bzl`, `package.json`, `release-please-config.json`, and
//! `.release-please-manifest.json` in lockstep.

use std::env;
use std::fs;

fn extract_json_string(text: &str, key: &str) -> String {
    let needle = format!("\"{}\"", key);
    let at = text
        .find(&needle)
        .unwrap_or_else(|| panic!("missing key {}", needle));
    let rest = text[at + needle.len()..].trim_start();
    let rest = rest
        .strip_prefix(':')
        .unwrap_or_else(|| panic!("expected ':' after {}", needle))
        .trim_start();
    let rest = rest
        .strip_prefix('"')
        .unwrap_or_else(|| panic!("expected string value for {}", needle));
    let end = rest
        .find('"')
        .unwrap_or_else(|| panic!("unterminated string for {}", needle));
    rest[..end].to_string()
}

fn extract_bzl_version(text: &str) -> String {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("TINKERGLASS_VERSION") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim_start();
                if let Some(rest) = rest.strip_prefix('"') {
                    if let Some(end) = rest.find('"') {
                        return rest[..end].to_string();
                    }
                }
            }
        }
    }
    panic!("TINKERGLASS_VERSION not found in version.bzl");
}

#[test]
fn versions_match_across_manifests() {
    let pkg = fs::read_to_string(env::var("PACKAGE_JSON").unwrap()).unwrap();
    let rp_cfg = fs::read_to_string(env::var("RP_CONFIG").unwrap()).unwrap();
    let rp_man = fs::read_to_string(env::var("RP_MANIFEST").unwrap()).unwrap();
    let bzl = fs::read_to_string(env::var("VERSION_BZL").unwrap()).unwrap();

    let pkg_ver = extract_json_string(&pkg, "version");
    let man_ver = extract_json_string(&rp_man, "apps/embedded/tinkerglass");
    let bzl_ver = extract_bzl_version(&bzl);

    assert_eq!(
        pkg_ver, man_ver,
        "package.json vs .release-please-manifest.json"
    );
    assert_eq!(pkg_ver, bzl_ver, "package.json vs version.bzl");
    assert!(rp_cfg.contains("\"component\": \"tinkerglass\""));
    assert!(rp_cfg.contains("\"path\": \"version.bzl\""));
}
