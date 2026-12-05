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

//! `read` with no agent key falls back to the caller's own GitHub credential;
//! writes never do.
//!
//! A cloud session holds a `GH_TOKEN` but no agent key. Reads run with that
//! token (it grants nothing the caller lacks, and `read` only runs reads);
//! every write still needs an agent's App token, so it fails with no key and
//! never reaches gh. The same holds when a key IS present but minting fails,
//! as in a cloud session, where the proxy refuses GitHub's token endpoint.
//! Run against the real binary with an empty (or unusable) key folder, an API
//! URL nothing answers, and a fake gh that records what it was called with.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn runfile(var: &str) -> PathBuf {
    let rel = std::env::var(var).unwrap_or_else(|_| panic!("{var} is set by the BUILD rule"));
    std::env::current_dir().unwrap().join(rel)
}

fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A gh that has no login (`gh auth token` fails) and otherwise prints the
/// token and arguments it ran with, and records that it ran.
fn fake_gh(bin: &Path) -> PathBuf {
    let gh = bin.join("gh");
    let calls = bin.join("gh.calls");
    std::fs::write(
        &gh,
        format!(
            "#!/usr/bin/env bash\n\
             if [ \"$1 $2\" = 'auth token' ]; then echo 'not logged in' >&2; exit 1; fi\n\
             echo \"$*\" >> '{}'\n\
             echo \"token=$GH_TOKEN args=$*\"\n",
            calls.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    gh
}

fn run(tag: &str, args: &[&str], gh_token: Option<&str>) -> (Output, String) {
    run_keys(tag, args, gh_token, false)
}

/// `with_key`: put a key for wren and atlas in the key folder. Minting still
/// fails (GITHUB_API_URL points at a closed port), as behind the cloud proxy.
fn run_keys(tag: &str, args: &[&str], gh_token: Option<&str>, with_key: bool) -> (Output, String) {
    run_keys_curl(tag, args, gh_token, with_key, None)
}

/// `curl_body`: put a fake curl first on PATH that prints this body and exits
/// 22, as curl --fail-with-body does for an HTTP error.
fn run_keys_curl(
    tag: &str,
    args: &[&str],
    gh_token: Option<&str>,
    with_key: bool,
    curl_body: Option<&str>,
) -> (Output, String) {
    let keys = scratch(&format!("{tag}-keys"));
    if with_key {
        for a in ["wren", "atlas"] {
            std::fs::write(
                keys.join(format!("{a}.pem")),
                "-----BEGIN RSA PRIVATE KEY-----\nnot-a-real-key\n-----END RSA PRIVATE KEY-----\n",
            )
            .unwrap();
        }
    }
    let home = scratch(&format!("{tag}-home"));
    let bin = scratch(&format!("{tag}-bin"));
    let gh = fake_gh(&bin);
    if let Some(body) = curl_body {
        let curl = bin.join("curl");
        std::fs::write(
            &curl,
            format!(
                "#!/usr/bin/env bash\ncat <<'EOF'\n{body}\nEOF\n\
                 echo 'curl: (22) The requested URL returned error: 403' >&2\nexit 22\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut c = Command::new(runfile("AGENT_APP_BIN"));
    c.args(args)
        .env_clear()
        .env("PATH", path)
        .env("HOME", &home)
        .env("AGENT_REGISTRY", runfile("AGENT_REGISTRY_TSV"))
        .env("AGENT_KEY_DIR", &keys)
        .env("GH_BIN", &gh)
        .env("GITHUB_API_URL", "http://127.0.0.1:9");
    if let Some(t) = gh_token {
        c.env("GH_TOKEN", t);
    }
    let o = c.output().expect("agent-app starts");
    let calls = std::fs::read_to_string(bin.join("gh.calls")).unwrap_or_default();
    (o, calls)
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn read_with_no_key_uses_gh_token() {
    for (tag, args) in [
        ("api", vec!["read", "api", "repos/o/r/pulls"]),
        ("agent", vec!["read", "--agent", "atlas", "pr", "list"]),
    ] {
        let (o, calls) = run(tag, &args, Some("tok-from-env"));
        let (out, errs) = (text(&o.stdout), text(&o.stderr));
        assert_eq!(
            o.status.code(),
            Some(0),
            "{tag}: stdout={out} stderr={errs}"
        );
        assert!(
            out.contains("token=tok-from-env"),
            "{tag}: gh did not get the caller's token: {out}"
        );
        assert!(
            errs.contains("key on this machine; reading with GH_TOKEN instead (reads only)"),
            "{tag}: the fallback is not announced: {errs}"
        );
        assert_eq!(calls.lines().count(), 1, "{tag}: gh calls: {calls}");
    }
}

#[test]
fn read_with_no_key_and_no_credential_reads_nothing() {
    let (o, calls) = run("nocred", &["read", "api", "repos/o/r/pulls"], None);
    let errs = text(&o.stderr);
    assert_ne!(o.status.code(), Some(0), "stderr={errs}");
    assert!(errs.contains("no fallback credential"), "{errs}");
    assert!(errs.contains("nothing was read"), "{errs}");
    assert!(calls.is_empty(), "gh ran: {calls}");
}

#[test]
fn a_write_with_no_key_never_falls_back() {
    for (tag, args) in [
        ("comment", vec!["pr-comment", "1", "--body", "x"]),
        ("create", vec!["pr-create", "--title", "t", "--body", "b"]),
        ("close", vec!["issue-close", "1"]),
    ] {
        let (o, calls) = run(tag, &args, Some("tok-from-env"));
        let errs = text(&o.stderr);
        assert_ne!(o.status.code(), Some(0), "{tag}: a write ran: {errs}");
        assert!(errs.contains("could not mint a token"), "{tag}: {errs}");
        assert!(!errs.contains("reads only"), "{tag}: fell back: {errs}");
        assert!(calls.is_empty(), "{tag}: gh ran: {calls}");
    }
}

#[test]
fn read_still_refuses_a_write_before_any_token() {
    let (o, calls) = run(
        "refuse",
        &["read", "pr", "merge", "1"],
        Some("tok-from-env"),
    );
    let errs = text(&o.stderr);
    assert_ne!(o.status.code(), Some(0), "{errs}");
    assert!(errs.contains("not a read"), "{errs}");
    assert!(calls.is_empty(), "gh ran: {calls}");
}

#[test]
fn read_with_a_key_that_fails_to_mint_uses_gh_token() {
    // 2026-12-03: cloud sessions got wren's key from Secret Manager, the proxy
    // refused every mint, and `read` failed instead of using GH_TOKEN.
    for (tag, args) in [
        ("kapi", vec!["read", "api", "repos/o/r/pulls"]),
        ("kagent", vec!["read", "--agent", "atlas", "pr", "list"]),
    ] {
        let (o, calls) = run_keys(tag, &args, Some("tok-from-env"), true);
        let (out, errs) = (text(&o.stdout), text(&o.stderr));
        assert_eq!(
            o.status.code(),
            Some(0),
            "{tag}: stdout={out} stderr={errs}"
        );
        assert!(out.contains("token=tok-from-env"), "{tag}: {out}");
        assert!(
            errs.contains("could not mint a token for the ")
                && errs.contains(" app; reading with GH_TOKEN instead (reads only)"),
            "{tag}: the fallback is not announced: {errs}"
        );
        assert_eq!(calls.lines().count(), 1, "{tag}: gh calls: {calls}");
    }
}

#[test]
fn read_with_a_key_that_fails_to_mint_and_no_credential_reads_nothing() {
    let (o, calls) = run_keys("knocred", &["read", "api", "repos/o/r/pulls"], None, true);
    let errs = text(&o.stderr);
    assert_ne!(o.status.code(), Some(0), "stderr={errs}");
    assert!(errs.contains("no fallback credential"), "{errs}");
    assert!(errs.contains("nothing was read"), "{errs}");
    assert!(calls.is_empty(), "gh ran: {calls}");
}

#[test]
fn a_write_with_a_key_that_fails_to_mint_never_falls_back() {
    for (tag, args) in [
        ("kcomment", vec!["pr-comment", "1", "--body", "x"]),
        ("kcreate", vec!["pr-create", "--title", "t", "--body", "b"]),
        ("kclose", vec!["issue-close", "1"]),
    ] {
        let (o, calls) = run_keys(tag, &args, Some("tok-from-env"), true);
        let errs = text(&o.stderr);
        assert_ne!(o.status.code(), Some(0), "{tag}: a write ran: {errs}");
        assert!(errs.contains("could not mint a token"), "{tag}: {errs}");
        assert!(!errs.contains("reads only"), "{tag}: fell back: {errs}");
        assert!(calls.is_empty(), "{tag}: gh ran: {calls}");
    }
}

/// 2026-12-05: behind the cloud proxy a write said only "curl: (22) ... 403"
/// and "could not mint", which read as GitHub refusing the key. It now says
/// what refused and that no agent token can be minted from this session.
#[test]
fn a_mint_the_cloud_proxy_refuses_says_so() {
    let body = r#"{"message": "Access to this GitHub API path is not permitted through this proxy.", "documentation_url": "https://docs.anthropic.com/en/docs/claude-code/github-actions"}"#;
    let (o, calls) = run_keys_curl(
        "proxymint",
        &["pr-comment", "1", "--body", "x"],
        Some("tok-from-env"),
        true,
        Some(body),
    );
    let errs = text(&o.stderr);
    assert_ne!(o.status.code(), Some(0), "a write ran: {errs}");
    assert!(errs.contains("could not mint a token"), "{errs}");
    assert!(
        errs.contains(
            "refused: Access to this GitHub API path is not permitted through this proxy."
        ),
        "the refusal's own message is shown: {errs}"
    );
    assert!(
        errs.contains("Claude Code cloud session"),
        "the cause is named: {errs}"
    );
    assert!(calls.is_empty(), "gh ran: {calls}");
}

#[test]
fn a_mint_github_refuses_shows_githubs_message_only() {
    let body = r#"{"message": "A JSON web token could not be decoded"}"#;
    let (o, _) = run_keys_curl(
        "ghmint",
        &["pr-comment", "1", "--body", "x"],
        Some("tok-from-env"),
        true,
        Some(body),
    );
    let errs = text(&o.stderr);
    assert!(
        errs.contains("refused: A JSON web token could not be decoded"),
        "{errs}"
    );
    assert!(
        !errs.contains("cloud session"),
        "not blamed on the proxy: {errs}"
    );
}
