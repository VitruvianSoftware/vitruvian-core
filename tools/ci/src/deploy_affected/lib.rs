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

//! deploy-affected — decide whether a push to main affects an app's
//! deployable artifacts, using the Bazel graph (target-determinator) instead
//! of directory path globs (#498). `bazel run //tools/ci:deploy_affected`;
//! the delivery orchestrator and delivery-drift run this binary directly.
//!
//! FAIL-OPEN INVARIANT: every uncertain or error path yields affected=true. A
//! redundant deploy is an idempotent blue-green no-op; a silently skipped one
//! is the bug this exists to prevent. The only way to get affected=false is a
//! successfully computed diff whose graph attribution says none of the deploy
//! targets changed AND no declared non-graph input changed.
//!
//! Environment: BUILDBUDDY_API_KEY (remote-cache auth for target-determinator;
//! unused in path-only mode), BEFORE_REV (the durable diff base from
//! resolve-deploy-base), AFTER_REV (default HEAD; delivery-drift judges one
//! commit at a time with it), FORCED_PUSH ("true" -> affected=true),
//! DEPLOY_TARGETS (space-separated deploy labels; unset = PATH-ONLY MODE, where
//! EXTRA_PATH_REGEX is the sole signal), EXTRA_PATH_REGEX / EXCLUDE_PATH_REGEX
//! (EREs anchored at path start), TD_BIN (an executable target-determinator to
//! use instead of downloading the pinned one; the test hook).
//!
//! Output: `affected=true|false` to $GITHUB_OUTPUT, and a
//! `deploy-affected: affected=<v> (<reason>)` line on stdout either way.

use shell_compat::{
    capture, cat, env, env_or_empty, err, indent, mktemp_dir, os, out, status, subst,
};
use std::process::Command;

// The pinned target-determinator: the prebuilt release binary, because the
// published Go module ships empty proto stubs and `go install` always fails.
// Bump TD_VERSION and TD_SHA256 together; TD_SHA256 is the sha256 of the
// `target-determinator.linux.amd64` asset for TD_VERSION.
const TD_VERSION: &str = "v0.34.0";
const TD_SHA256: &str = "115e1c63d39e2cd0d0b011c9fadc80f059f021176a4ae0de2232cdd83b1f8011";

fn emit(value: &[u8], reason: &[u8], class: &[u8]) -> i32 {
    out(&cat(&[
        b"deploy-affected: affected=",
        value,
        b" (",
        reason,
        b")\n",
    ]));
    if class == b"degraded" {
        out(&cat(&[
            b"::warning title=deploy-gate-fallback::deploy gate degraded -- failing OPEN to deploy (",
            reason,
            b")\n",
        ]));
        if let Some(summary_path) = env("GITHUB_STEP_SUMMARY") {
            if !summary_path.is_empty() {
                let data = cat(&[
                    b"### \xe2\x9a\xa0 deploy-gate fallback (degraded)\n\n",
                    b"- reason: ", reason, b"\n",
                    b"- consequence: deployed without graph attribution (fail-open, idempotent blue-green)\n",
                    b"- if this recurs, the gate fast path is broken (see #503): check the target-determinator pin in tools/ci/src/deploy_affected/lib.rs\n",
                ]);
                let _ = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(shell_compat::path(&summary_path))
                    .and_then(|mut f| {
                        use std::io::Write;
                        f.write_all(&data)
                    });
            }
        }
    }
    if let Some(gh_output) = env("GITHUB_OUTPUT") {
        if !gh_output.is_empty() {
            let _ = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(shell_compat::path(&gh_output))
                .and_then(|mut f| {
                    use std::io::Write;
                    f.write_all(&cat(&[b"affected=", value, b"\n"]))
                });
        }
    }
    if value == b"true" || value == b"false" {
        0
    } else {
        1
    }
}

fn grep_ere(text: &[u8], pattern: &[u8]) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let mut cmd = Command::new("grep");
    cmd.arg("-E")
        .arg(os(pattern))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    shell_compat::status_with_input(0, &mut cmd, text, true) == 0
}

/// `grep <flag> <pattern>` over `text`: (exited 0, stdout). stdin is fed from
/// its own thread while this one drains stdout; writing it all first
/// deadlocks once grep's output fills the pipe (64 KiB). None when grep could
/// not be started or waited on.
fn grep_pipe(flag: &str, pattern: &[u8], text: &[u8]) -> Option<(bool, Vec<u8>)> {
    let mut child = Command::new("grep")
        .arg(flag)
        .arg(os(pattern))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let input = text.to_vec();
    // A write error (grep exited early) is fine: grep's verdict stands.
    let writer = std::thread::spawn(move || {
        use std::io::Write;
        let _ = stdin.write_all(&input);
    });
    let o = child.wait_with_output();
    let _ = writer.join();
    let o = o.ok()?;
    Some((o.status.success(), o.stdout))
}

fn grep_ere_output(text: &[u8], pattern: &[u8]) -> Vec<u8> {
    if pattern.is_empty() {
        return Vec::new();
    }
    match grep_pipe("-E", pattern, text) {
        Some((true, out)) => subst(out),
        _ => Vec::new(),
    }
}

fn grep_ere_invert(text: &[u8], pattern: &[u8]) -> Vec<u8> {
    if pattern.is_empty() {
        return text.to_vec();
    }
    match grep_pipe("-Ev", pattern, text) {
        // Exit 1 (every line matched) still means "these lines remain": none.
        Some((_, out)) => subst(out),
        None => Vec::new(),
    }
}

/// `[ -x path ]`: exists and has an execute bit (a directory counts, as in
/// test(1); running it then fails, which the caller treats as degraded).
fn is_executable(p: &[u8]) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(shell_compat::path(p))
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn fetch_td() -> Result<Vec<u8>, Vec<u8>> {
    if let Some(bin) = env("TD_BIN") {
        if !bin.is_empty() {
            if is_executable(&bin) {
                out(&cat(&[b"td-lib: using TD_BIN override at ", &bin, b"\n"]));
                return Ok(bin);
            }
            return Err(cat(&[b"TD_BIN='", &bin, b"' is not an executable"]));
        }
    }

    let r = capture(0, Command::new("uname").arg("-s"));
    let uname_s = subst(r.stdout);
    let r2 = capture(0, Command::new("uname").arg("-m"));
    let uname_m = subst(r2.stdout);

    if uname_s != b"Linux" || uname_m != b"x86_64" {
        return Err(cat(&[
            b"no pinned target-determinator binary for ",
            &uname_s,
            b"/",
            &uname_m,
        ]));
    }

    let asset = b"target-determinator.linux.amd64";
    let tmp = mktemp_dir().map_err(|e| format!("mktemp failed: {}", e).into_bytes())?;
    let td_path = cat(&[&tmp, b"/target-determinator"]);
    let url = cat(&[
        b"https://github.com/bazel-contrib/target-determinator/releases/download/",
        TD_VERSION.as_bytes(),
        b"/",
        asset,
    ]);
    out(&cat(&[
        b"td-lib: downloading target-determinator ",
        TD_VERSION.as_bytes(),
        b" (",
        asset,
        b")...\n",
    ]));
    let rc = status(
        82,
        Command::new("curl")
            .arg("-fsSL")
            .arg("--retry")
            .arg("4")
            .arg("--retry-delay")
            .arg("2")
            .arg("--retry-all-errors")
            .arg("-o")
            .arg(os(&td_path))
            .arg(os(&url)),
        false,
    );
    if rc != 0 {
        return Err(cat(&[b"target-determinator download failed (", &url, b")"]));
    }

    let sha_file = cat(&[&td_path, b".sha256"]);
    let sha_content = cat(&[TD_SHA256.as_bytes(), b"  ", &td_path]);
    let _ = shell_compat::write_file(&sha_file, &sha_content, 0o644);

    let rc = status(
        87,
        Command::new("sha256sum")
            .arg("--check")
            .arg("--status")
            .arg(os(&sha_file)),
        true,
    );
    if rc != 0 {
        return Err(cat(&[
            b"target-determinator checksum mismatch (expected ",
            TD_SHA256.as_bytes(),
            b" for ",
            asset,
            b")",
        ]));
    }

    let _ = std::fs::set_permissions(
        shell_compat::path(&td_path),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    );
    Ok(td_path)
}

pub fn run(_args: &[Vec<u8>]) -> i32 {
    let deploy_targets = env_or_empty("DEPLOY_TARGETS");
    let extra_path_regex = env_or_empty("EXTRA_PATH_REGEX");
    let exclude_path_regex = env_or_empty("EXCLUDE_PATH_REGEX");
    let before_rev = env_or_empty("BEFORE_REV");
    let after_rev = shell_compat::env_or("AFTER_REV", b"HEAD");
    let forced_push = shell_compat::env_or("FORCED_PUSH", b"false");

    if deploy_targets.is_empty() && extra_path_regex.is_empty() {
        err(b"deploy-affected: DEPLOY_TARGETS is unset (path-only mode) but EXTRA_PATH_REGEX is also empty -- refusing to run with no affected signal at all\n");
        return 1;
    }

    // 1. diff base
    if forced_push == b"true" {
        return emit(
            b"true",
            b"forced push -- no trustworthy diff base",
            b"expected",
        );
    }
    if before_rev.is_empty() {
        return emit(
            b"true",
            &cat(&[b"BEFORE_REV '' unset or does not resolve to a commit"]),
            b"expected",
        );
    }
    let r = capture(
        123,
        Command::new("git")
            .arg("rev-parse")
            .arg("--verify")
            .arg("--quiet")
            .arg(os(&cat(&[&before_rev, b"^{commit}"]))),
    );
    if !r.ok() {
        return emit(
            b"true",
            &cat(&[
                b"BEFORE_REV '",
                &before_rev,
                b"' unset or does not resolve to a commit",
            ]),
            b"expected",
        );
    }

    // --no-renames keeps the diff tree-only (partial clones never need to fetch
    // historical blobs for rename similarity) and ensures moving a file OUT of
    // a watched path still lists the old path as changed.
    let diff_r = capture(
        127,
        Command::new("git")
            .arg("diff")
            .arg("--no-renames")
            .arg("--name-only")
            .arg(os(&before_rev))
            .arg(os(&after_rev))
            .arg("--"),
    );
    if !diff_r.ok() {
        if !diff_r.stderr.is_empty() {
            err(&diff_r.stderr);
        }
        return emit(
            b"true",
            b"git diff failed -- cannot determine changed files",
            b"degraded",
        );
    }
    let changed_files = subst(diff_r.stdout);
    if changed_files.is_empty() {
        return emit(
            b"false",
            &cat(&[b"no changed files vs ", &before_rev]),
            b"expected",
        );
    }
    out(b"deploy-affected: changed files:\n");
    out(&indent(&changed_files));
    out(b"\n");

    // Release-please guard
    let range_r = capture(
        149,
        Command::new("git")
            .arg("log")
            .arg("--pretty=%s")
            .arg(os(&cat(&[&before_rev, b"..", &after_rev]))),
    );
    let range_msgs = subst(range_r.stdout);
    if !range_msgs.is_empty() {
        let non_release = grep_ere_invert(&range_msgs, b"^chore\\((main|release)\\): release");
        if non_release.is_empty() {
            let first_msg = shell_compat::first_line(&range_msgs);
            return emit(
                b"false",
                &cat(&[
                    b"every commit in ",
                    &before_rev,
                    b"..",
                    &after_rev,
                    b" is a release-please version bump ('",
                    &first_msg,
                    b"') -- skipping dev deploy (promotes via release tag)",
                ]),
                b"expected",
            );
        }
    }

    // 2. non-graph inputs
    if !extra_path_regex.is_empty() {
        let anchored = cat(&[b"^(", &extra_path_regex, b")"]);
        let matched = grep_ere_output(&changed_files, &anchored);
        let matched = if !exclude_path_regex.is_empty() && !matched.is_empty() {
            let excl = cat(&[b"^(", &exclude_path_regex, b")"]);
            grep_ere_invert(&matched, &excl)
        } else {
            matched
        };
        if !matched.is_empty() {
            let reason = if !exclude_path_regex.is_empty() {
                cat(&[
                    b"path matched ",
                    &extra_path_regex,
                    b" (excluding ",
                    &exclude_path_regex,
                    b")",
                ])
            } else {
                cat(&[b"path matched ", &extra_path_regex])
            };
            return emit(b"true", &reason, b"expected");
        }
    }

    if deploy_targets.is_empty() {
        return emit(
            b"false",
            b"no path matched (path-only mode -- DEPLOY_TARGETS unset, no graph universe to attribute against)",
            b"expected",
        );
    }

    // 3. global-impact guard
    let gi_1 = grep_ere(
        &changed_files,
        b"^(MODULE\\.bazel|MODULE\\.bazel\\.lock|\\.bazelrc|\\.bazelversion|BUILD$|gazelle_python\\.yaml$)",
    );
    let gi_2 = if !gi_1 {
        let tools_lines = grep_ere_output(&changed_files, b"^tools/");
        if !tools_lines.is_empty() {
            let excluded = grep_ere_invert(
                &tools_lines,
                b"^tools/(ci/|cluster/|conformance/|copybara/|deploy/|doctor/|format/|gcp-secrets/|gitops/|license/|lint/|release/|rotate-buildbuddy-key/|saas-cli/|scripts/|sync-env-secrets/|worktree/|owners/|boundaries/|pipeline/|repin$)",
            );
            !excluded.is_empty()
        } else {
            false
        }
    } else {
        false
    };
    if gi_1 || gi_2 {
        return emit(b"true", b"global-impact file changed", b"expected");
    }

    // 4. graph attribution
    let td = match fetch_td() {
        Ok(p) => p,
        Err(e) => {
            return emit(
                b"true",
                &cat(&[b"target-determinator unavailable (", &e, b")"]),
                b"degraded",
            );
        }
    };

    let mut td_universe = Vec::new();
    for t in shell_compat::ifs_split(&deploy_targets) {
        if !td_universe.is_empty() {
            td_universe.extend_from_slice(b" + ");
        }
        td_universe.extend_from_slice(&t);
    }

    let head_r = capture(
        0,
        Command::new("git").args(["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]),
    );
    let after_r = capture(
        0,
        Command::new("git")
            .args(["rev-parse", "--verify", "--quiet"])
            .arg(os(&cat(&[&after_rev, b"^{commit}"]))),
    );
    if !head_r.ok() || !after_r.ok() {
        return emit(
            b"true",
            b"AFTER_REV does not resolve to a commit",
            b"degraded",
        );
    }
    let head_oid = subst(head_r.stdout);
    let after_oid = subst(after_r.stdout);

    struct WorktreeGuard {
        tmp_parent: std::path::PathBuf,
        wt_path: std::path::PathBuf,
    }
    impl Drop for WorktreeGuard {
        fn drop(&mut self) {
            let _ = Command::new("git")
                .args(["worktree", "remove", "--force"])
                .arg(&self.wt_path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            let _ = std::fs::remove_dir_all(&self.tmp_parent);
        }
    }

    let mut _wt_guard: Option<WorktreeGuard> = None;
    let mut td_cwd: Option<std::path::PathBuf> = None;
    if after_oid != head_oid {
        let tmp = match mktemp_dir() {
            Ok(d) => d,
            Err(_) => {
                return emit(
                    b"true",
                    b"mktemp failed for AFTER_REV worktree",
                    b"degraded",
                );
            }
        };
        let tmp_parent = shell_compat::path(&tmp).to_path_buf();
        let wt_path = tmp_parent.join("wt");
        let guard = WorktreeGuard {
            tmp_parent,
            wt_path: wt_path.clone(),
        };
        let add_r = capture(
            0,
            Command::new("git")
                .args(["worktree", "add", "--detach", "--quiet"])
                .arg(&wt_path)
                .arg(os(&after_oid)),
        );
        if !add_r.ok() {
            if !add_r.stderr.is_empty() {
                err(&add_r.stderr);
            }
            return emit(
                b"true",
                b"git worktree add for AFTER_REV failed",
                b"degraded",
            );
        }
        _wt_guard = Some(guard);
        td_cwd = Some(wt_path);
    }

    let td_bin = std::fs::canonicalize(shell_compat::path(&td))
        .unwrap_or_else(|_| shell_compat::path(&td).to_path_buf());

    let bb_key = env_or_empty("BUILDBUDDY_API_KEY");
    out(&cat(&[
        b"deploy-affected: computing affected deploy targets since ",
        &before_rev,
        b" (universe: ",
        &td_universe,
        b")...\n",
    ]));

    let td_out = match std::fs::File::create("deploy-affected.txt") {
        Ok(f) => f,
        Err(e) => {
            err(&cat(&[
                b"deploy-affected: deploy-affected.txt: ",
                shell_compat::strerror(&e).as_bytes(),
                b"\n",
            ]));
            return emit(
                b"true",
                b"target-determinator returned non-zero",
                b"degraded",
            );
        }
    };
    let mut td_cmd = Command::new(&td_bin);
    td_cmd
        .arg("--bazel")
        .arg("bazel")
        .arg("--targets")
        .arg(os(&td_universe))
        .arg("--bazel-opts=--config=remotecache-ci")
        .arg(os(&cat(&[
            b"--bazel-opts=--remote_header=x-buildbuddy-api-key=",
            &bb_key,
        ])))
        .arg("--before-query-error-behavior=ignore-and-build-all")
        .arg(os(&before_rev))
        .stdout(std::process::Stdio::from(td_out));
    if let Some(ref dir) = td_cwd {
        td_cmd.current_dir(dir);
    }
    let rc = status(208, &mut td_cmd, false);
    if rc != 0 {
        return emit(
            b"true",
            b"target-determinator returned non-zero",
            b"degraded",
        );
    }

    let content = std::fs::read("deploy-affected.txt").unwrap_or_default();
    if !content.is_empty() {
        out(b"deploy-affected: affected deploy target(s):\n");
        out(&indent(&content));
        return emit(
            b"true",
            b"deploy target(s) affected by the diff",
            b"expected",
        );
    }
    emit(
        b"false",
        b"no deploy target affected by the diff",
        b"expected",
    )
}
