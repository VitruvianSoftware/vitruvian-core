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

//! RedactionTest: secrets are taken out of what the log keeps, and
//! ordinary commands are left alone.

use agent_guard::redact::redact;

use crate::common::*;

#[test]
fn redacts() {
    let _l = shared();
    let cases: [(&str, &str); 27] = [
        ("mysql -phunter2 db", "hunter2"),
        ("psql postgres://app:s3cr3t@db:5432/x", "s3cr3t"),
        (
            "redis-cli -u redis://default:r3dispass@host:6379",
            "r3dispass",
        ),
        ("curl -u admin:adm1npass https://x", "adm1npass"), // gitleaks:allow
        ("curl --user admin:adm1npass https://x", "adm1npass"), // gitleaks:allow
        ("gh secret set FOO --body s3cretvalue", "s3cretvalue"),
        ("gh secret set FOO -b 'two words'", "two words"),
        (
            "gh secret set FOO --body=\"quoted value\" -R x/y",
            "quoted value",
        ),
        ("curl -H 'X-Api-Key: k3yvalue' https://x", "k3yvalue"), // gitleaks:allow
        (
            "curl -H 'X-Auth-Token: t0kenvalue' https://x", // gitleaks:allow
            "t0kenvalue",
        ),
        (
            "curl -H 'PRIVATE-TOKEN: glvalue123' https://x", // gitleaks:allow
            "glvalue123",
        ),
        (
            "curl 'https://x?key=AIzaSyA1234567890abcdefghijklmnopqrstuv'", // gitleaks:allow
            "AIzaSyA1234567890abcdefghijklmnopqrstuv",                      // gitleaks:allow
        ),
        (
            "echo ghs_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123",
            "ghs_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123",
        ),
        (
            "echo github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
            "github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
        ),
        (
            "echo xoxb-1234567890-abcdefghij",
            "xoxb-1234567890-abcdefghij",
        ),
        (
            "echo xoxp-1234567890-abcdefghij",
            "xoxp-1234567890-abcdefghij",
        ),
        (
            "echo sk-ant-api03-abcdefghijklmnopqrstuvwxyz",
            "sk-ant-api03-abcdefghijklmnopqrstuvwxyz",
        ),
        ("tool --password=hunter2", "hunter2"),
        ("tool --password hunter2", "hunter2"),
        ("curl 'https://x/?token=abc123def'", "abc123def"),
        (
            "GH_TOKEN=ghs_abcdefghijklmnopqrstuvwxyz0123 gh pr list",
            "ghs_abcdefghijklmnopqrstuvwxyz0123",
        ),
        (
            "curl -H 'Authorization: Bearer sekrit-value-123' https://x", // gitleaks:allow
            "sekrit-value-123",
        ),
        (
            "curl -H \"Authorization: token abcdefgh12345\" x", // gitleaks:allow
            "abcdefgh12345",
        ),
        ("git clone https://user:pa55word@github.com/x/y", "pa55word"),
        (
            "echo ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
            "ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
        ),
        ("API_KEY=xyz789 ./run", "xyz789"),
        ("vault login --token s.abcdef", "s.abcdef"),
    ];
    for (t, secret) in cases {
        let out = redact(t);
        assert!(!out.contains(secret), "{}: {}", t, out);
        assert!(out.contains("[REDACTED]"), "{}: {}", t, out);
    }
}

/// A stateless installation token, built at run time so no token-shaped
/// literal is committed: `ghs_<app id>_<JWT>`, the signature ending in `sig_end`.
fn stateless(payload_reps: usize, sig_end: &str) -> String {
    format!(
        "{}_1234567_eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.{}.{}{sig_end}",
        ["gh", "s"].concat(),
        "eyJpc3MiOiIxMjM0NTY3In0-x_Y".repeat(payload_reps),
        "Ab-9_x".repeat(15),
    )
}

/// A GitHub App installation token in the stateless format GitHub has issued
/// since 2026-10-02 (`ghs_<app id>_<JWT>`) is redacted whole.
#[test]
fn redacts_a_stateless_installation_token_whole() {
    let _l = shared();
    let token = stateless(9, "");
    assert_eq!(
        token.len(),
        383,
        "the length of a token minted on 2026-12-04"
    );
    for (cmd, want) in [
        (format!("echo {token}"), "echo [REDACTED]".to_string()),
        (format!("echo {token}."), "echo [REDACTED].".to_string()),
        (
            format!("tool \"{token}\" x"),
            "tool \"[REDACTED]\" x".to_string(),
        ),
        (
            format!("curl -s https://api.github.com/x?t={token}&y=1"),
            "curl -s https://api.github.com/x?t=[REDACTED]&y=1".to_string(),
        ),
        // `\b` misses these; a letter right before is all that stops a match.
        (
            format!("echo MY_TOKEN_{token}"),
            "echo MY_TOKEN_[REDACTED]".to_string(),
        ),
        (
            format!("echo run 42{token} x"),
            "echo run 42[REDACTED] x".to_string(),
        ),
    ] {
        let out = redact(&cmd);
        assert_eq!(out, want);
        for part in [
            "eyJpc3MiOiIxMjM0NTY3",
            "Ab-9_xAb-9_x",
            "eyJhbGci",
            "1234567",
        ] {
            assert!(!out.contains(part), "{part} kept: {out}");
        }
    }
}

/// A signature can end in `-` (a base64url character), and a token can be
/// longer than any bound: neither leaves a character of it behind.
#[test]
fn redacts_a_stateless_token_ending_in_a_dash_or_longer_than_any_bound() {
    let _l = shared();
    for (token, after) in [
        (stateless(9, "-"), " x"),
        (stateless(9, "--"), "."),
        (stateless(60, "Q"), ""),
        // An app id longer than any GitHub issues.
        (stateless(9, "").replacen("1234567", &"9".repeat(25), 1), ""),
        // A header that is not the usual `eyJ…` JSON start.
        (stateless(9, "").replacen("_eyJhbGci", "_QUJDREVG", 1), ""),
    ] {
        let out = redact(&format!("echo {token}{after}"));
        assert_eq!(
            out,
            format!("echo [REDACTED]{after}"),
            "{} chars",
            token.len()
        );
    }
}

/// A classic-shaped run is redacted to its end, however long.
#[test]
fn redacts_a_long_classic_run_whole() {
    let _l = shared();
    let run = format!("{}_{}", ["gh", "s"].concat(), "Ab9".repeat(500));
    assert_eq!(redact(&format!("echo {run} x")), "echo [REDACTED] x");
}

/// Only the stateless shape (`<digits>_` and three `.` parts) reaches past
/// letters and digits, so names that merely start with a GitHub prefix keep
/// what they kept before.
#[test]
fn github_prefixed_names_keep_what_they_kept() {
    let _l = shared();
    for (t, want) in [
        (
            "grep ghu_user_profile_settings_name_here x",
            "grep ghu_user_profile_settings_name_here x",
        ),
        ("cat ghs_1234567_notajwt.txt", "cat ghs_1234567_notajwt.txt"),
        ("cat ghs_1234567_a..b.txt", "cat ghs_1234567_a..b.txt"),
        (
            "echo xghp_notatoken_but_long_enough_here",
            "echo xghp_notatoken_but_long_enough_here",
        ),
        // A classic-shaped run is a token, but what follows `.` is kept.
        ("see ghp_abcdefghijklmnopqrst.md", "see [REDACTED].md"),
    ] {
        assert_eq!(redact(t), want);
    }
}

#[test]
fn leaves_ordinary_commands_alone() {
    let _l = shared();
    for t in [
        "git log --oneline",
        "go test ./...",
        "gh pr view 12",
        "git log -p 5",
        "git log -p -5",
        "patch -p1 < x.diff",
        "git apply -p2 x.patch",
        "find . -print",
        "find . -path ./x -prune",
        "sudo -u james ls",
        "mkdir -p a/b",
        "gh secret list",
        "ssh -p 2222 host",
    ] {
        assert_eq!(redact(t), t);
    }
}
