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

//! Asks one question for the merge queue: has this exact code already passed
//! this check on its pull request? (#2841)
//!
//! WHY. The queue re-tests every PR on top of the newest main. When main has
//! not moved since the PR's own checks ran, the queue's trial commit holds the
//! very same files the PR run already tested, and the re-test can only repeat
//! the answer (or trip over a flaky test). A replay of 103 queue entries on
//! 2026-10-07..09 found 23 such entries; five checked by hand all matched.
//!
//! HOW. "The same files" is decided by git's tree hash of HEAD, which is equal
//! exactly when every file is byte-for-byte equal, however the commit was made.
//! A PR run that passes uploads an artifact named passed-<check>-<tree>.
//! `lookup` in the queue looks for that name and then confirms the run behind
//! it: same repository (not a fork), a pull_request run of the expected
//! workflow, concluded success.
//!
//! It never fails the job and never says "hit" on doubt: any error, any field
//! that does not match, is a miss, and a miss means "run the tests as usual".
//!
//! A second question, for a push to main (#3418): did the merge queue already
//! pass this workflow on this exact code? The queue squash-merges, so the
//! commit that lands on main has the same tree its merge_group run tested, and
//! re-testing it can only repeat the answer or trip over a flaky test. `queued`
//! lists this workflow's newest successful merge_group runs and looks for one
//! whose head commit has HEAD's tree. Same rule: doubt is a miss, and a miss
//! runs everything as before. A direct push, or a queue run that went red or
//! never happened, finds nothing.
//!
//! How many files the push changed does not matter: an upstream sync of a
//! thousand files is read commit by commit, past the 300 GitHub's compare
//! answer holds, and one that changed nothing is a hit like any other.
//!
//! The tree is checked first. When it matches but the push changed a file an
//! Actions cache saved by these workflows on main is keyed on (MODULE.bazel,
//! a keyed go.sum, ...; DEFAULT_CACHE_KEY_REGEX lists each with its key), the
//! answer is `hit-cache-key`, not `hit`. Those caches live per branch: one
//! saved by a queue run sits on the queue's temporary branch, where pull
//! requests cannot read it. Only a run on main saves them where pull requests
//! look, and only when the key moves, so the jobs that save them still run.
//! macOS jobs save none of those, so `hit-cache-key` also prints `skip_mac=true` and
//! the workflows skip their macOS jobs (#6734's queue starved behind them).
//! Anything a workflow does not know reads as "not hit": it runs everything.
//! CACHE_KEY_REGEX overrides the list.
//!
//! Some macOS jobs do save a main-only cache (ci.yaml macos-build saves
//! vitruvian-speaker's SwiftPM build). A workflow names the files its key is
//! read from in MAC_CACHE_KEY_REGEX, and may name the key's prefix in
//! MAC_CACHE_SEED_PREFIX: when the queue passed this tree and either a push
//! moved such a file or main holds no cache under that prefix yet, `queued`
//! prints `mac_cache=true` and no `skip_mac`, so the macOS job runs on main
//! and saves it. With a Linux key moved too the verdict stays
//! `hit-cache-key`; without one it is `hit-mac-cache-key`, which a workflow
//! reads as a hit for its Linux jobs. Both default to empty, which changes
//! nothing, and any doubt about the cache listing reads as "not empty".
//!
//! Usage:
//!   queue_fast_pass tree              print tree= and marker= for HEAD
//!   queue_fast_pass lookup <check>    also print verdict=hit|miss, run=, reason=
//!   queue_fast_pass queued            the same three (verdict=hit|hit-cache-key|
//!                                     hit-mac-cache-key|miss, skip_mac=true with
//!                                     hit-cache-key unless mac_cache=true), for a
//!                                     push to main
//!
//! Every line printed to stdout is also appended to $GITHUB_OUTPUT when set.
//!
//! Env: GH_TOKEN (needs actions: read), GITHUB_REPOSITORY, WORKFLOW_PATH
//! (optional for lookup, required for queued, e.g.
//! .github/workflows/presubmit.yaml: the run must be of it). queued also reads
//! PUSH_BEFORE (main's commit before the push) and FORCED_PUSH, and the
//! optional MAC_CACHE_KEY_REGEX and MAC_CACHE_SEED_PREFIX (needs actions: read
//! for the cache listing).

use shell_compat::{capture, cat, env, env_or_empty, err, out, subst};
use std::process::Command;

fn log(msg: &[u8]) {
    err(&cat(&[b"queue-fast-pass: ", msg, b"\n"]));
}

fn emit(line: &[u8]) {
    out(&cat(&[line, b"\n"]));
    if let Some(gh_output) = env("GITHUB_OUTPUT") {
        if !gh_output.is_empty() {
            let _ = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(shell_compat::path(&gh_output))
                .and_then(|mut f| {
                    use std::io::Write;
                    f.write_all(&cat(&[line, b"\n"]))
                });
        }
    }
}

fn finish(verdict: &[u8], reason: &[u8], run_id: &[u8]) -> i32 {
    finish_with(verdict, reason, run_id, false)
}

/// `mac_cache` true: a macOS job must run on main to save its cache, so
/// `mac_cache=true` is printed and `skip_mac` never is.
fn finish_with(verdict: &[u8], reason: &[u8], run_id: &[u8], mac_cache: bool) -> i32 {
    emit(&cat(&[b"verdict=", verdict]));
    // Only ever "true", and only with hit-cache-key when no macOS cache needs
    // saving: every other answer leaves it unset, and an unset or empty value
    // runs the macOS jobs.
    if verdict == HIT_CACHE_KEY && !mac_cache {
        emit(b"skip_mac=true");
    }
    if mac_cache {
        emit(b"mac_cache=true");
    }
    emit(&cat(&[b"run=", run_id]));
    emit(&cat(&[b"reason=", reason]));
    log(&cat(&[verdict, b": ", reason]));
    0
}

fn is_hex(s: &[u8]) -> bool {
    !s.is_empty() && s.len() >= 40 && s.len() <= 64 && s.iter().all(|&c| c.is_ascii_hexdigit())
}

fn is_valid_check_name(s: &[u8]) -> bool {
    if s.is_empty() {
        return false;
    }
    let first = s[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    s.iter()
        .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn is_workflow_path(s: &[u8]) -> bool {
    let prefix = b".github/workflows/";
    if !s.starts_with(prefix) {
        return false;
    }
    let rest = &s[prefix.len()..];
    if rest.is_empty() {
        return false;
    }
    // Must end in .yml or .yaml
    let ends_yml = rest.ends_with(b".yml");
    let ends_yaml = rest.ends_with(b".yaml");
    if !ends_yml && !ends_yaml {
        return false;
    }
    // Characters before the extension must be [A-Za-z0-9._-]
    let name_end = if ends_yaml {
        rest.len() - 5
    } else {
        rest.len() - 4
    };
    let name = &rest[..name_end];
    if name.is_empty() {
        return false;
    }
    name.iter()
        .all(|&c| c.is_ascii_alphanumeric() || c == b'.' || c == b'_' || c == b'-')
}

fn has_nonzero_hex(s: &[u8]) -> bool {
    s.iter()
        .any(|&c| c != b'0' && c.is_ascii_hexdigit() && c != b'\n')
}

fn basename_of_path(p: &[u8]) -> Vec<u8> {
    match p.iter().rposition(|&c| c == b'/') {
        Some(i) => p[i + 1..].to_vec(),
        None => p.to_vec(),
    }
}

fn gh_api(path: &[u8]) -> Option<Vec<u8>> {
    let r = capture(
        0,
        Command::new("gh")
            .arg("api")
            .arg(shell_compat::os(path))
            .stderr(std::process::Stdio::null()),
    );
    if r.ok() {
        Some(r.stdout)
    } else {
        None
    }
}

fn jq_raw_with_args(json: &[u8], args: &[(&str, &[u8])], filter: &str) -> Option<Vec<u8>> {
    let mut cmd = Command::new("jq");
    cmd.arg("-r");
    for (name, val) in args {
        cmd.arg("--arg");
        cmd.arg(*name);
        cmd.arg(shell_compat::os(val));
    }
    cmd.arg(filter)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    match cmd.spawn() {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = stdin.write_all(json);
            }
            match child.wait_with_output() {
                Ok(o) if o.status.success() => Some(subst(o.stdout)),
                _ => None,
            }
        }
        Err(_) => None,
    }
}

fn jq_er_with_args(json: &[u8], args: &[(&str, &[u8])], filter: &str) -> Option<Vec<u8>> {
    let mut cmd = Command::new("jq");
    cmd.arg("-er");
    for (name, val) in args {
        cmd.arg("--arg");
        cmd.arg(*name);
        cmd.arg(shell_compat::os(val));
    }
    cmd.arg(filter)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    match cmd.spawn() {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = stdin.write_all(json);
            }
            match child.wait_with_output() {
                Ok(o) if o.status.success() => Some(subst(o.stdout)),
                _ => None,
            }
        }
        Err(_) => None,
    }
}

fn grep_m1_e(pattern: &[u8], text: &[u8]) -> Option<Vec<u8>> {
    let mut cmd = Command::new("grep");
    cmd.arg("-m1")
        .arg("-E")
        .arg(shell_compat::os(pattern))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    match cmd.spawn() {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = stdin.write_all(text);
            }
            match child.wait_with_output() {
                Ok(o) if o.status.success() => Some(subst(o.stdout)),
                _ => None,
            }
        }
        Err(_) => None,
    }
}

fn get_tree_hash() -> Vec<u8> {
    let r = capture(
        0,
        Command::new("git")
            .arg("rev-parse")
            .arg("--verify")
            .arg("--quiet")
            .arg("HEAD^{tree}")
            .stderr(std::process::Stdio::null()),
    );
    if r.ok() {
        subst(r.stdout)
    } else {
        Vec::new()
    }
}

fn get_head_sha() -> Vec<u8> {
    let r = capture(
        0,
        Command::new("git")
            .arg("rev-parse")
            .arg("--verify")
            .arg("--quiet")
            .arg("HEAD")
            .stderr(std::process::Stdio::null()),
    );
    if r.ok() {
        subst(r.stdout)
    } else {
        Vec::new()
    }
}

fn do_lookup(repo: &[u8], marker: &[u8], check: &[u8], workflow_path: &[u8]) -> i32 {
    let api_path = cat(&[
        b"repos/",
        repo,
        b"/actions/artifacts?name=",
        marker,
        b"&per_page=30",
    ]);
    let found = match gh_api(&api_path) {
        Some(f) => f,
        None => return finish(b"miss", b"could not list artifacts", b""),
    };

    let jq_filter = concat!(
        "[.artifacts[]?",
        " | select(.name == $name and .expired == false)",
        " | select(.workflow_run.id != null)",
        " | select(.workflow_run.head_repository_id == .workflow_run.repository_id)]",
        " | sort_by(.created_at) | reverse | .[].workflow_run.id"
    );
    let runs = match jq_raw_with_args(&found, &[("name", marker)], jq_filter) {
        Some(r) => r,
        None => return finish(b"miss", b"could not read the artifact list", b""),
    };

    if runs.is_empty() {
        return finish(
            b"miss",
            &cat(&[b"no earlier run passed ", check, b" on this exact tree"]),
            b"",
        );
    }

    let mut why = b"no matching run".to_vec();
    for id_line in shell_compat::lines(&runs) {
        if id_line.is_empty() {
            continue;
        }
        let id_s = std::str::from_utf8(&id_line).unwrap_or("");
        if id_s.parse::<u64>().is_err() {
            continue;
        }

        let run_path = cat(&[b"repos/", repo, b"/actions/runs/", &id_line]);
        let run_json = match gh_api(&run_path) {
            Some(r) => r,
            None => {
                why = cat(&[b"could not read run ", &id_line]);
                continue;
            }
        };

        let jq_validate = concat!(
            "if .event != \"pull_request\" then \"run \\(.id) is a \\(.event) run, not a pull_request run\"",
            " elif .conclusion != \"success\" then \"run \\(.id) concluded \\(.conclusion // \"nothing yet\")\"",
            " elif .head_repository.full_name != $repo then \"run \\(.id) came from a fork\"",
            " elif $path != \"\" and .path != $path then \"run \\(.id) is of \\(.path), not \\($path)\"",
            " else \"\" end"
        );
        let bad = match jq_raw_with_args(
            &run_json,
            &[("repo", repo), ("path", workflow_path)],
            jq_validate,
        ) {
            Some(b) => b,
            None => {
                why = cat(&[b"could not read run ", &id_line]);
                continue;
            }
        };

        if bad.is_empty() {
            return finish(
                b"hit",
                &cat(&[
                    b"run ",
                    &id_line,
                    b" passed ",
                    check,
                    b" on this exact tree",
                ]),
                &id_line,
            );
        }
        why = bad;
    }

    finish(b"miss", &why, b"")
}

/// The files a change to which moves the key of an Actions cache that a
/// Presubmit or CI job saves on main (and nowhere else). Each entry, and the
/// key that reads it:
///
/// - `MODULE.bazel`: the LLVM contents cache, `llvm_cache_key <os>
///   hashFiles('MODULE.bazel')` (.github/actions/llvm-cache-restore), saved by
///   GitHub-hosted Linux jobs on main.
/// - `go.mod` (root): setup-go's default `cache-dependency-path` and the
///   `go-version-file` most callers pass (.github/actions/setup-go,
///   cache_key.py), saved on main only. `go.sum` (root) is kept as well.
/// - `apps/cli/vitruvian-devx/go.{mod,sum}`: ci.yaml go-lint-devx's setup-go
///   `go-version-file` and `cache-dependency-path`.
/// - `apps/*/*/infra/**/go.sum`, `infrastructure/pulumi/**/go.sum`,
///   `packages/pulumi/examples/**/go.sum`: the setup-go
///   `cache-dependency-path` of ci.yaml's and presubmit.yaml's Pulumi jobs.
/// - `.golangci.y(a)ml`: kept, as golangci-lint-action keeps a cache of its
///   own and what feeds its key is not pinned down here.
///
/// Left out, each because only `.github/workflows/bazel-repo-cache.yaml`
/// saves the cache it keys (setup-bazel runs with `cache-save: false`;
/// conformance's CACHESAVE holds that), and that workflow has its own push
/// trigger, so skipping Presubmit or CI costs it nothing:
/// - `MODULE.bazel.lock`, `.bazelversion`: only
///   `setup-bazel-1-<platform>-repository-full-hashFiles('MODULE.bazel',
///   'MODULE.bazel.lock', '.bazelversion')`, and for `.bazelversion` also
///   bazel-contrib/setup-bazel's bazelisk cache, saved only by
///   bazel-repo-cache-warm in save mode.
/// - `go.work`, `go.work.sum` and every other `go.mod`/`go.sum` (Courier's
///   engine, Tesla MCP, the SDK and its samples): only
///   `bazel-gomod-1-<platform>-hashFiles(...)`, or no key at all.
/// - `.bazelrc`: no cache key reads it. `.xcode-version`: only macOS keys
///   (ci.yaml's speaker-swiftpm), which MAC_CACHE_KEY_REGEX covers.
///
/// CACHE_KEY_REGEX overrides the list (an extended regex, one path a line).
pub const DEFAULT_CACHE_KEY_REGEX: &str = concat!(
    "^(MODULE\\.bazel|go\\.(mod|sum)",
    "|apps/cli/vitruvian-devx/go\\.(mod|sum)",
    "|apps/[^/]+/[^/]+/infra/(.+/)?go\\.sum",
    "|infrastructure/pulumi/(.+/)?go\\.sum",
    "|packages/pulumi/examples/(.+/)?go\\.sum)$",
    "|(^|/)\\.golangci\\.ya?ml$"
);

/// What `queued` says when the merge queue passed this exact tree but the
/// push moved a main-only cache key: the jobs that save those caches still
/// run, macOS jobs (which save none) do not.
pub const HIT_CACHE_KEY: &[u8] = b"hit-cache-key";

/// What `queued` says when the merge queue passed this exact tree, no Linux
/// main-only cache key moved, but a macOS job's main-only cache needs saving
/// (MAC_CACHE_KEY_REGEX matched, or MAC_CACHE_SEED_PREFIX found no cache):
/// the Linux jobs skip as on a hit, and only that macOS job runs.
pub const HIT_MAC_CACHE_KEY: &[u8] = b"hit-mac-cache-key";

/// A cache key prefix safe to put in a query string as it is.
fn is_cache_prefix(s: &[u8]) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.iter()
            .all(|&c| c.is_ascii_alphanumeric() || c == b'.' || c == b'_' || c == b'-')
}

/// True only when GitHub answers, cleanly, that no Actions cache key starts
/// with `prefix`. Any error or odd reply is false: a GitHub hiccup must never
/// claim a macOS runner.
fn mac_cache_is_empty(repo: &[u8], prefix: &[u8]) -> bool {
    if !is_cache_prefix(prefix) {
        log(&cat(&[
            b"MAC_CACHE_SEED_PREFIX '",
            prefix,
            b"' is not a plain key prefix; ignored",
        ]));
        return false;
    }
    let path = cat(&[
        b"repos/",
        repo,
        b"/actions/caches?key=",
        prefix,
        b"&per_page=1",
    ]);
    let json = match gh_api(&path) {
        Some(j) => j,
        None => {
            log(b"could not list the Actions caches; assuming the macOS cache exists");
            return false;
        }
    };
    match jq_raw_with_args(
        &json,
        &[],
        "if (.total_count | type) == \"number\" then .total_count == 0 else error(\"no total_count\") end",
    ) {
        Some(v) => v == b"true",
        None => {
            log(b"could not read the Actions cache list; assuming the macOS cache exists");
            false
        }
    }
}

/// The most files GitHub's compare answer lists; at this many the list may be
/// cut short, and no further page holds the rest.
const COMPARE_FILE_LIMIT: usize = 300;

/// GitHub lists at most 3,000 files of one commit: 30 pages of 100.
const COMMIT_FILES_PER_PAGE: usize = 100;
const COMMIT_FILE_PAGES: usize = 30;

/// The files the push from `before` to `head` changed, one path a line; empty
/// when it changed none (an upstream sync another one already landed). `None`
/// on any doubt that the list is whole.
///
/// The compare answer holds at most 300 files, which an upstream sync passes,
/// so a longer list is read commit by commit: a commit's own files come in
/// pages. That can name a file two commits change and change back, which only
/// ever runs more.
fn changed_files(repo: &[u8], before: &[u8], head: &[u8]) -> Option<Vec<u8>> {
    let compare = gh_api(&cat(&[b"repos/", repo, b"/compare/", before, b"...", head]))?;
    let count = file_count(&compare)?;
    if count < COMPARE_FILE_LIMIT {
        return jq_er_with_args(&compare, &[], "[.files[].filename] | join(\"\\n\")");
    }
    // Every commit of the push, or nothing: the compare answer pages these too.
    let shas = jq_er_with_args(
        &compare,
        &[],
        "if .total_commits == (.commits | length) and .total_commits > 0 then .commits[].sha else error(\"cut short\") end",
    )?;
    let mut files = Vec::new();
    for sha in shell_compat::lines(&shas) {
        if !is_hex(&sha) {
            return None;
        }
        for listed in commit_files(repo, &sha)? {
            files.extend_from_slice(&listed);
            files.push(b'\n');
        }
    }
    Some(files)
}

/// The files one commit changed, a joined list per page, or `None` when
/// GitHub may have cut the list short.
fn commit_files(repo: &[u8], sha: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut pages = Vec::new();
    for page in 1..=COMMIT_FILE_PAGES {
        let json = gh_api(&cat(&[
            b"repos/",
            repo,
            b"/commits/",
            sha,
            format!("?per_page={COMMIT_FILES_PER_PAGE}&page={page}").as_bytes(),
        ]))?;
        let count = file_count(&json)?;
        if count > 0 {
            pages.push(jq_er_with_args(
                &json,
                &[],
                "[.files[].filename] | join(\"\\n\")",
            )?);
        }
        if count < COMMIT_FILES_PER_PAGE {
            return Some(pages);
        }
    }
    None
}

/// How many files `json` lists. An answer with no `files` list is an error,
/// not zero: jq's `null | length` is 0.
fn file_count(json: &[u8]) -> Option<usize> {
    let n = jq_er_with_args(
        json,
        &[],
        "if (.files | type) == \"array\" then .files | length else error(\"no files\") end",
    )?;
    std::str::from_utf8(&n).ok()?.trim().parse().ok()
}

fn do_queued(repo: &[u8], tree: &[u8]) -> i32 {
    let path = env_or_empty("WORKFLOW_PATH");
    if !is_workflow_path(&path) {
        return finish(b"miss", b"WORKFLOW_PATH is not a workflow file", b"");
    }

    let forced = shell_compat::env_or("FORCED_PUSH", b"false");
    if forced == b"true" {
        return finish(b"miss", b"a forced push rewrote main's history", b"");
    }

    let before = env_or_empty("PUSH_BEFORE");
    if !is_hex(&before) || !has_nonzero_hex(&before) {
        return finish(b"miss", b"no commit before this push to compare with", b"");
    }

    let head = get_head_sha();
    if head.is_empty() {
        return finish(b"miss", b"could not read HEAD", b"");
    }

    // First: did a green merge_group run of this workflow test this exact
    // tree? Without one nothing else matters, and the answer is a miss.
    let wf_basename = basename_of_path(&path);
    let runs_path = cat(&[
        b"repos/",
        repo,
        b"/actions/workflows/",
        &wf_basename,
        b"/runs?event=merge_group&status=success&per_page=30",
    ]);
    let found = match gh_api(&runs_path) {
        Some(f) => f,
        None => return finish(b"miss", b"could not list merge queue runs", b""),
    };

    let jq_filter = concat!(
        "[.workflow_runs[]?",
        " | select(.event == \"merge_group\" and .conclusion == \"success\")",
        " | select(.head_repository.full_name == $repo and .path == $path)",
        " | select(.head_commit.tree_id == $tree)]",
        " | first | .id // \"\""
    );
    let id = match jq_raw_with_args(
        &found,
        &[("tree", tree), ("repo", repo), ("path", &path)],
        jq_filter,
    ) {
        Some(i) => i,
        None => return finish(b"miss", b"could not read the merge queue runs", b""),
    };

    // Validate the id is numeric
    let id_s = std::str::from_utf8(&id).unwrap_or("");
    if id_s.parse::<u64>().is_err() {
        return finish(
            b"miss",
            &cat(&[
                b"no green merge queue run of ",
                &wf_basename,
                b" on this exact tree",
            ]),
            b"",
        );
    }
    let passed = cat(&[
        b"merge queue run ",
        &id,
        b" passed ",
        &wf_basename,
        b" on this exact tree",
    ]);

    // Then: what did the push change? A doubt here is still a miss.
    let files = match changed_files(repo, &before, &head) {
        Some(f) => f,
        None => return finish(b"miss", b"could not list the files this push changed", b""),
    };

    // A main-only cache key moved: the jobs that save those caches run, so
    // this is not a plain hit. macOS jobs save none of these (setup-bazel
    // runs with cache-save: false; the LLVM cache is saved by Linux jobs
    // only) and their BuildBuddy results are content-addressed, already
    // uploaded by the queue run on this tree, so they need not run again,
    // unless a macOS cache of their own needs saving (below).
    let keys = shell_compat::env_or("CACHE_KEY_REGEX", DEFAULT_CACHE_KEY_REGEX.as_bytes());
    let linux_hit = grep_m1_e(&keys, &files);

    // A macOS job that does save a main-only cache (MAC_CACHE_KEY_REGEX names
    // the files its key reads) runs when its key moved, or when main holds no
    // such cache yet (MAC_CACHE_SEED_PREFIX), so the first save happens.
    let mac_keys = env_or_empty("MAC_CACHE_KEY_REGEX");
    let mac_hit_file = if !mac_keys.is_empty() {
        grep_m1_e(&mac_keys, &files)
    } else {
        None
    };
    let seed_prefix = env_or_empty("MAC_CACHE_SEED_PREFIX");
    let mac_cache_empty =
        mac_hit_file.is_none() && !seed_prefix.is_empty() && mac_cache_is_empty(repo, &seed_prefix);
    let mac_needs_cache = mac_hit_file.is_some() || mac_cache_empty;
    let mac_why = match &mac_hit_file {
        Some(f) => cat(&[
            f,
            b" changed, which moves a macOS cache key saved only on main, so that macOS job runs",
        ]),
        None => cat(&[
            b"main holds no Actions cache starting ",
            &seed_prefix,
            b", so the macOS job that saves it runs",
        ]),
    };

    match (linux_hit, mac_needs_cache) {
        (Some(hit_file), false) => finish(
            HIT_CACHE_KEY,
            &cat(&[
                &passed,
                b"; ",
                &hit_file,
                b" changed, and caches keyed on it are saved only by a run on main,",
                b" so the jobs that save them run (macOS jobs save none and are skipped)",
            ]),
            &id,
        ),
        (Some(hit_file), true) => finish_with(
            HIT_CACHE_KEY,
            &cat(&[
                &passed,
                b"; ",
                &hit_file,
                b" changed, and caches keyed on it are saved only by a run on main,",
                b" so the jobs that save them run; ",
                &mac_why,
            ]),
            &id,
            true,
        ),
        (None, true) => finish_with(
            HIT_MAC_CACHE_KEY,
            &cat(&[&passed, b"; ", &mac_why]),
            &id,
            true,
        ),
        (None, false) => finish(b"hit", &passed, &id),
    }
}

pub fn run(args: &[Vec<u8>]) -> i32 {
    let mode = if !args.is_empty() {
        args[0].clone()
    } else {
        Vec::new()
    };
    let check_arg = if args.len() > 1 {
        args[1].clone()
    } else {
        Vec::new()
    };

    let check = match mode.as_slice() {
        b"tree" => {
            if check_arg.is_empty() {
                b"presubmit".to_vec()
            } else {
                check_arg.clone()
            }
        }
        b"lookup" => check_arg.clone(),
        b"queued" => b"presubmit".to_vec(),
        _ => {
            log(b"usage: queue_fast_pass tree | lookup <check> | queued");
            return 2;
        }
    };

    if !is_valid_check_name(&check) {
        log(&cat(&[
            b"check name must be lowercase letters, digits and dashes, got '",
            &check,
            b"'",
        ]));
        return 2;
    }

    let tree = get_tree_hash();
    if !is_hex(&tree) {
        emit(b"tree=");
        emit(b"marker=");
        if mode == b"tree" {
            return 0;
        }
        return finish(b"miss", b"could not read the tree hash of HEAD", b"");
    }

    let marker = cat(&[b"passed-", &check, b"-", &tree]);
    emit(&cat(&[b"tree=", &tree]));
    emit(&cat(&[b"marker=", &marker]));

    if mode == b"tree" {
        return 0;
    }

    let repo = env_or_empty("GITHUB_REPOSITORY");
    if repo.is_empty() {
        return finish(b"miss", b"GITHUB_REPOSITORY is not set", b"");
    }

    if mode == b"queued" {
        return do_queued(&repo, &tree);
    }

    let workflow_path = env_or_empty("WORKFLOW_PATH");
    do_lookup(&repo, &marker, &check, &workflow_path)
}
