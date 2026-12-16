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

use super::*;

fn r(t: &str) -> String {
    redact(t, &[])
}

#[test]
fn saved_values_go_wherever_they_appear() {
    let saved = vec!["s3cr3t-value-123".to_string(), "short".to_string()];
    let out = redact("x s3cr3t-value-123y and (s3cr3t-value-123) short", &saved);
    assert_eq!(out, format!("x {MARK}y and ({MARK}) short"));
}

#[test]
fn a_longer_saved_value_goes_whole_before_one_it_contains() {
    let saved = vec!["abcdefgh".to_string(), "abcdefgh-ijkl".to_string()];
    assert_eq!(redact("<abcdefgh-ijkl>", &saved), format!("<{MARK}>"));
}

#[test]
fn bearer_and_basic_credentials() {
    assert_eq!(
        r("Authorization: Bearer abc.def-ghi_jkl"),
        format!("Authorization: {MARK}")
    );
    assert_eq!(
        r("sent bearer abcdefgh12345 ok"),
        format!("sent bearer {MARK} ok")
    );
    assert_eq!(r("Basic dXNlcjpwYXNz"), format!("Basic {MARK}"));
    // Ordinary prose is left alone.
    assert_eq!(r("the basic idea"), "the basic idea");
}

#[test]
fn jwts() {
    let jwt = "eyJhbGciOiJFZERTQSJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJlLWJ5dGVz";
    assert_eq!(r(&format!("got {jwt} back")), format!("got {MARK} back"));
}

#[test]
fn well_known_token_prefixes() {
    // Each fake token is put together here, so no token-shaped text sits
    // in the source for secret scanners to flag.
    for (prefix, body) in [
        ("ghp", "_0123456789abcdefABCDEF"),
        ("github_pat", "_11ABCDEFG0123456789_abcdef"),
        ("sk_live", "_0123456789abcdef"),
        ("xoxb", "-1234-5678-abcdefgh"),
        ("AKIA", "IOSFODNN7EXAMPLE"),
    ] {
        let t = format!("{prefix}{body}");
        assert_eq!(r(&format!("a {t} b")), format!("a {MARK} b"), "{t}");
    }
}

#[test]
fn values_of_secret_keys() {
    assert_eq!(
        r(r#"{"access_token":"abc","refresh_token": "def", "expires_at_unix": 9}"#),
        format!(r#"{{"access_token":"{MARK}","refresh_token": "{MARK}", "expires_at_unix": 9}}"#)
    );
    assert_eq!(
        r("https://x.example/cb?code=1&token=abc123&state=s"),
        format!("https://x.example/cb?code=1&token={MARK}&state=s")
    );
    assert_eq!(r("password: hunter2"), format!("password: {MARK}"));
    assert_eq!(r("X-Api-Key = k1k2k3"), format!("X-Api-Key = {MARK}"));
    assert_eq!(
        r("Cookie: a=1; b=2\nnext line"),
        format!("Cookie: {MARK}\nnext line")
    );
    assert_eq!(
        r("VITRUVIAN_COURIER_TOKEN=vct_abc"),
        format!("VITRUVIAN_COURIER_TOKEN={MARK}")
    );
}

#[test]
fn ordinary_log_lines_are_unchanged() {
    for line in [
        "vrelay: no Vitruvian Courier token is saved, so its tools are off",
        "vrelay: link down: the relay closed the link",
        "Link:     connected",
        "Sign-in:  signed in",
        "Rules:    paused in rules.toml (applies when vrelay runs)",
        "vrelay 0.1.8",
        "naïve unicode → fine",
    ] {
        assert_eq!(r(line), line);
    }
}

#[test]
fn a_nested_object_is_checked_by_its_own_keys() {
    assert_eq!(
        r(r#"{"tokens": {"access_token": "x1"}}"#),
        format!(r#"{{"tokens": {{"access_token": "{MARK}"}}}}"#)
    );
}

#[test]
fn key_forms_cover_hex_and_base64() {
    let forms = key_forms(&[0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xfe]);
    assert!(forms.contains(&"abcdef0123456789fe".to_string()));
    assert!(forms.contains(&"ABCDEF0123456789FE".to_string()));
    assert!(forms.iter().any(|f| f == "q83vASNFZ4n+"));
    assert!(forms.iter().any(|f| f == "q83vASNFZ4n-"));
    assert!(key_forms(&[]).is_empty());
}
