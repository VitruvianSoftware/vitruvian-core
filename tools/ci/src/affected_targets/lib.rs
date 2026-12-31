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

//! affected-targets — build + test the repo against the BuildBuddy remote,
//! skipping only the diffs that provably need no Bazel work at all.

use shell_compat::{
    capture, cat, env, env_or, env_or_empty, indent, is_file, os, out, status, subst,
};
use std::process::Command;

/// `[ -x "$f" ]` for a regular file: executable by someone (the original's test).
fn is_executable_file(p: &[u8]) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(shell_compat::path(p))
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Set whenever a `grep` could not run or exited with an error (status 2+, as
/// opposed to 0 = matched, 1 = no match). Classification that depends on grep
/// must then treat the answer as unknown, which means "sweep everything".
static GREP_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn note_grep_status(code: i32) {
    if code != 0 && code != 1 {
        GREP_FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The planner's stderr capture; removed before the process ends, however it ends.
static PLAN_ERR: std::sync::Mutex<Option<Vec<u8>>> = std::sync::Mutex::new(None);

fn remove_plan_err() {
    if let Some(p) = PLAN_ERR.lock().unwrap().take() {
        let _ = std::fs::remove_file(shell_compat::path(&p));
    }
}

fn grep_failed() -> bool {
    GREP_FAILED.load(std::sync::atomic::Ordering::SeqCst)
}

fn grep_evc(text: &[u8], pattern: &[u8]) -> Vec<u8> {
    if pattern.is_empty() {
        return text.to_vec();
    }
    let mut cmd = Command::new("grep");
    cmd.arg("-E")
        .arg("-v")
        .arg("-c")
        .arg(os(pattern))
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
                Ok(o) => {
                    note_grep_status(o.status.code().unwrap_or(2));
                    subst(o.stdout)
                }
                Err(_) => {
                    note_grep_status(2);
                    Vec::new()
                }
            }
        }
        Err(_) => {
            note_grep_status(2);
            Vec::new()
        }
    }
}

fn grep_ere_output(text: &[u8], pattern: &[u8]) -> Vec<u8> {
    if pattern.is_empty() {
        return Vec::new();
    }
    let mut cmd = Command::new("grep");
    cmd.arg("-E")
        .arg(os(pattern))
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
                Ok(o) => {
                    note_grep_status(o.status.code().unwrap_or(2));
                    if o.status.success() {
                        subst(o.stdout)
                    } else {
                        Vec::new()
                    }
                }
                Err(_) => {
                    note_grep_status(2);
                    Vec::new()
                }
            }
        }
        Err(_) => {
            note_grep_status(2);
            Vec::new()
        }
    }
}

fn jq_str(json: &[u8], filter: &str) -> Vec<u8> {
    let mut cmd = Command::new("jq");
    cmd.arg("-r")
        .arg(filter)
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
                Ok(o) if o.status.success() => subst(o.stdout),
                _ => Vec::new(),
            }
        }
        Err(_) => Vec::new(),
    }
}

fn jq_lines(json: &[u8], filter: &str) -> Vec<Vec<u8>> {
    let raw = jq_str(json, filter);
    if raw.is_empty() {
        return Vec::new();
    }
    shell_compat::lines(&raw)
}

/// Whether the change reaches everything, by the presubmit planner's own
/// rule (`plan::check_global_impact`): root build files, and any `tools/` path
/// that is not one of the planner's inert tools, runtime wrappers, docs files
/// or scoped toolchains, nor a graph-scoped tools/ file the dependency graph
/// accounts for. One list for the planner, this gate and the deploy gate, so
/// they cannot drift (they did: this gate's copy was shorter than the
/// planner's). A change that is not global goes on to the planner, which
/// works out what it reaches. The reason names the file.
///
/// The change's own files are judged on the checkout (the working directory,
/// the revision being tested), as the planner judges them: whether a
/// graph-scoped BUILD file declares a toolchain or platform takes its
/// content.
fn global_impact_reason(changed_files: &[u8]) -> Option<String> {
    let files = file_list(changed_files);
    let root = std::env::current_dir()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_else(|_| ".".to_string());
    let (global, reason) = plan::check_global_impact_in(&root, &files);
    global.then_some(reason)
}

/// Whether files that changed between two older commits (the dependency
/// map's and the diff base) reach everything. Their content at those commits
/// is not in the checkout, so this is the path-only rule, which counts every
/// graph-scoped tools/ BUILD file as global: the planner's own
/// earlier_map_base does the same.
fn is_global_impact(changed_files: &[u8]) -> bool {
    plan::check_global_impact(&file_list(changed_files)).0
}

fn file_list(changed_files: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(changed_files)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

fn run_full_sweep(reason: &[u8], class: &[u8], bb_key: &[u8]) -> ! {
    if class == b"expected" {
        out(&cat(&[
            b"::notice::affected-targets: full //... sweep (",
            reason,
            b")\n",
        ]));
    } else {
        out(&cat(&[
            b"::warning title=affected-selection-fallback::affected-targets fast path degraded -- full //... sweep (",
            reason,
            b")\n",
        ]));
        if let Some(summary_path) = env("GITHUB_STEP_SUMMARY") {
            if !summary_path.is_empty() {
                let data = cat(&[
                    b"### \xe2\x9a\xa0 affected-selection fallback (degraded)\n\n",
                    b"- reason: ",
                    reason,
                    b"\n",
                    b"- consequence: this run paid a full `//...` sweep instead of affected targets\n",
                    b"- if this recurs across runs, the fast path is broken (see #503): check the TD pin (TD_VERSION in `tools/ci/src/deploy_affected/lib.rs`) and the runner platform\n",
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
    let remote_config = cat(&[b"--config=remote"]);
    let remote_header = cat(&[b"--remote_header=x-buildbuddy-api-key=", bb_key]);
    remove_plan_err();
    // `set -e` in the original: a red build ends the run with its status and the
    // tests are never started; a red test run is the run's status.
    for verb in ["build", "test"] {
        let mut cmd = Command::new("bazel");
        cmd.arg(verb)
            .arg(os(&remote_config))
            .arg(os(&remote_header));
        // setup-bazel points every --config=remote build's gRPC log at
        // $RUNNER_TEMP/bazel-remote-grpc.log, and Bazel rewrites that file on
        // every build, so the test run below would erase what the build
        // logged. Give the build its own file: .github/actions/
        // remote-fallback-report reads every bazel-remote-grpc*.log and warns
        // when remote execution failed and Bazel fell back to this runner.
        if verb == "build" {
            if let Some(dir) = shell_compat::env("RUNNER_TEMP").filter(|d| !d.is_empty()) {
                cmd.arg(os(&cat(&[
                    b"--remote_grpc_log=",
                    &dir,
                    b"/bazel-remote-grpc-sweep-build.log",
                ])));
            }
        }
        if verb == "test" {
            cmd.arg(SKIP_GO_MODULE_CACHE);
            if let Some(retry) = queue_retry() {
                cmd.arg(retry);
            }
        }
        let rc = status(0, cmd.arg("//..."), false);
        if rc != 0 {
            std::process::exit(rc);
        }
    }
    std::process::exit(0);
}

/// Leaves out the tests tagged `go-module-cache` (every pulumi_go_test): they
/// run `go test` themselves and download Go modules outside Bazel. Each one
/// runs in its own presubmit unit instead (pipeline_unit's go_module_cache),
/// which restores the warm module cache and turns the proxy off, and which
/// the presubmit plan starts only when that test is affected. Run here they
/// would hit proxy.golang.org on every affected run. The generator refuses a
/// pulumi_go_test without such a unit, so skipping them here drops nothing.
/// Defined in .bazelrc (`test:skip-go-module-cache`), test command only.
pub const SKIP_GO_MODULE_CACHE: &str = "--config=skip-go-module-cache";

/// In the merge queue a failing test runs once more. A test that fails and
/// then passes on the same code passes the run as FLAKY, and
/// //tools/ci:flaky_record files it from the run's log once the run ends, so
/// a flake is recorded, never passed silently (docs/engineering/flaky-tests.md).
/// A test that fails twice fails the run as before.
///
/// Queue runs only: on a pull request a failure stays red at once, and the
/// flag is left out of every other run. It changes no cache key (measured
/// 2026-12-18: a test passed without it is served from the cache with it).
pub const QUEUE_RETRY: &str = "--flaky_test_attempts=2";

/// [`QUEUE_RETRY`] when this run is a merge-queue run, else nothing.
pub fn queue_retry() -> Option<&'static str> {
    (env_or_empty("GITHUB_EVENT_NAME") == b"merge_group").then_some(QUEUE_RETRY)
}

/// The tests every run here leaves out on purpose, as a `bazel query`
/// `attr(tags, ...)` pattern matching the exact tag in the printed list
/// ("[a, b]"): go-module-cache (each runs in its own presubmit unit) and
/// quarantine (a flaky test being fixed; it runs nightly, .bazelrc).
pub const SKIPPED_TAGS: &str = r"[\[ ](go-module-cache|quarantine)[,\]]";

/// Whether `targets` hold at least one test the runs here leave out on
/// purpose ([`SKIPPED_TAGS`]). Asked only after `bazel test` found no test to
/// run (exit 4), so a yes means those skips left nothing else. Any query
/// error is a no: the caller then keeps its old answer for exit 4.
fn affected_tests_are_all_skipped_on_purpose(targets: &[Vec<u8>]) -> bool {
    if targets.is_empty() {
        return false;
    }
    let set = targets
        .iter()
        .map(|t| String::from_utf8_lossy(t).into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    let expr = format!("attr(tags, \"{SKIPPED_TAGS}\", tests(set({set})))");
    let r = capture(
        0,
        Command::new("bazel")
            .arg("query")
            .arg("--output=label")
            .arg(expr),
    );
    r.ok() && r.stdout.iter().any(|b| !b.is_ascii_whitespace())
}

pub fn run(args: &[Vec<u8>]) -> i32 {
    let rc = run_inner(args);
    remove_plan_err();
    rc
}

fn run_inner(_args: &[Vec<u8>]) -> i32 {
    // The original read ${BUILDBUDDY_API_KEY} under `set -u`: unset is an error
    // (set but empty, as on a fork's pull request, is not).
    let bb_key = match env("BUILDBUDDY_API_KEY") {
        Some(k) => k,
        None => {
            shell_compat::err(b"affected-targets: BUILDBUDDY_API_KEY: unbound variable\n");
            return 1;
        }
    };
    let base_ref = env_or_empty("BASE_REF");
    let mut before_rev = env_or_empty("BEFORE_REV");
    let forced_push = env_or("FORCED_PUSH", b"false");

    // --- 1. before-revision ---
    if forced_push == b"true" {
        run_full_sweep(
            b"forced push -- no trustworthy diff base",
            b"expected",
            &bb_key,
        );
    }

    if !before_rev.is_empty() {
        let r = capture(
            0,
            Command::new("git")
                .arg("rev-parse")
                .arg("--verify")
                .arg("--quiet")
                .arg(os(&cat(&[&before_rev, b"^{commit}"]))),
        );
        if !r.ok() {
            run_full_sweep(
                &cat(&[
                    b"BEFORE_REV '",
                    &before_rev,
                    b"' does not resolve to a commit",
                ]),
                b"expected",
                &bb_key,
            );
        }
        out(&cat(&[
            b"affected-targets: before-rev (explicit) = ",
            &before_rev,
            b"\n",
        ]));
    } else if !base_ref.is_empty() {
        let r = capture(
            0,
            Command::new("git")
                .arg("merge-base")
                .arg(os(&cat(&[b"origin/", &base_ref])))
                .arg("HEAD"),
        );
        if !r.ok() {
            run_full_sweep(
                &cat(&[b"could not compute merge-base against origin/", &base_ref]),
                b"degraded",
                &bb_key,
            );
        }
        before_rev = subst(r.stdout);
        out(&cat(&[
            b"affected-targets: before-rev (merge-base) = ",
            &before_rev,
            b"\n",
        ]));
    } else {
        run_full_sweep(
            b"neither BEFORE_REV nor BASE_REF is set",
            b"degraded",
            &bb_key,
        );
    }

    // --- 2. global-impact guard ---
    let diff_r = capture(
        0,
        Command::new("git")
            .arg("diff")
            .arg("--name-only")
            .arg(os(&before_rev))
            .arg("--"),
    );
    // A diff that failed is not "no changes": with nothing to compare there is
    // nothing safe to skip, so sweep everything. (The shell original exited 0
    // here and tested nothing.)
    if !diff_r.ok() {
        run_full_sweep(
            &cat(&[
                b"git diff against ",
                &before_rev,
                b" failed -- cannot tell what changed",
            ]),
            b"degraded",
            &bb_key,
        );
    }
    let changed_files = subst(diff_r.stdout);
    if changed_files.is_empty() {
        out(&cat(&[
            b"affected-targets: no changed files detected vs ",
            &before_rev,
            b"; nothing to do.\n",
        ]));
        return 0;
    }
    out(b"affected-targets: changed files:\n");
    out(&indent(&changed_files));
    out(b"\n");

    // --- docs/metadata-only fast path ---
    // A .txt is docs only under docs/ or as a license text; any other may be
    // data a build, test or tool reads (#7190). Same set as relevant_paths.
    GREP_FAILED.store(false, std::sync::atomic::Ordering::SeqCst);
    let non_doc = grep_evc(
        &changed_files,
        b"^(gitops/|docs/|\\.agents/(agents|skills|rules)/|apps/web/vitruviansoftware-dev/)|\\.(\
md|png|jpg|jpeg|svg)$|(^|/)((OFL|LICENSE)[^/]*\\.txt|catalog-info\\.yaml|OWNERS|CODEOWNERS)$",
    );
    // Docs-only needs a positive, parsed count of zero. A grep that failed or
    // printed something else is "don't know", never "nothing to test".
    let non_doc_count: Option<i64> = if grep_failed() {
        None
    } else {
        std::str::from_utf8(&non_doc)
            .ok()
            .and_then(|s| s.trim().parse().ok())
    };
    // A pip lock (requirements/all.txt) ends in .txt but is a lockfile: the
    // planner's own rule (plan::is_pip_lock) keeps it out of the docs set.
    let pip_lock = file_list(&changed_files)
        .into_iter()
        .find(|f| plan::is_pip_lock(f));
    if let Some(f) = &pip_lock {
        out(format!("affected-targets: {f} is a pip lock, not docs\n").as_bytes());
    }
    match non_doc_count {
        Some(0) if pip_lock.is_none() => {
            out(b"::notice::affected-targets: all changed files are docs/gitops/markdown/metadata-only \xe2\x86\x92 nothing to build or test.\n");
            return 0;
        }
        Some(_) => {}
        None => run_full_sweep(
            b"could not classify the changed files (grep failed)",
            b"degraded",
            &bb_key,
        ),
    }

    if let Some(why) = global_impact_reason(&changed_files) {
        run_full_sweep(
            &cat(&[b"global-impact file changed (", why.as_bytes(), b")"]),
            b"expected",
            &bb_key,
        );
    }

    // --- 3. Change detection plan via //tools/pipeline:plan ---
    let rdeps_map = env_or_empty("RDEPS_MAP");
    let plan_budget_sec: i64 = std::str::from_utf8(&env_or("PLAN_BUDGET_SEC", b"120"))
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(120);

    let mut plan_base = before_rev.clone();
    let map_max_behind: i64 = std::str::from_utf8(&env_or("MAP_MAX_BEHIND", b"9"))
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(9);

    if !rdeps_map.is_empty() && is_file(&rdeps_map) {
        let map_commit = jq_str(
            &std::fs::read(shell_compat::path(&rdeps_map)).unwrap_or_default(),
            ".commit // \"\"",
        );
        let base_sha_r = capture(
            0,
            Command::new("git")
                .arg("rev-parse")
                .arg("--verify")
                .arg("--quiet")
                .arg(os(&cat(&[&before_rev, b"^{commit}"]))),
        );
        let base_sha = subst(base_sha_r.stdout);

        let is_hex40 = map_commit.len() == 40 && map_commit.iter().all(|&b| b.is_ascii_hexdigit());

        if is_hex40 && !base_sha.is_empty() && map_commit != base_sha {
            let anc = status(
                0,
                Command::new("git")
                    .arg("merge-base")
                    .arg("--is-ancestor")
                    .arg(os(&map_commit))
                    .arg(os(&base_sha)),
                true,
            );
            if anc != 0 {
                out(&cat(&[
                    b"affected-targets: dependency map is for ",
                    &map_commit[..12.min(map_commit.len())],
                    b", not an ancestor of the diff base -- not used\n",
                ]));
            } else {
                let behind_r = capture(
                    0,
                    Command::new("git")
                        .arg("rev-list")
                        .arg("--count")
                        .arg(os(&cat(&[&map_commit, b"..", &base_sha]))),
                );
                let behind: i64 = std::str::from_utf8(&subst(behind_r.stdout))
                    .ok()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
                if behind > map_max_behind {
                    out(&cat(&[
                        b"affected-targets: dependency map is ",
                        behind.to_string().as_bytes(),
                        b" commits behind the diff base (limit ",
                        map_max_behind.to_string().as_bytes(),
                        b") -- not used\n",
                    ]));
                } else {
                    let gi_diff_r = capture(
                        0,
                        Command::new("git")
                            .arg("diff")
                            .arg("--name-only")
                            .arg(os(&map_commit))
                            .arg(os(&base_sha))
                            .arg("--"),
                    );
                    let gi_ok = gi_diff_r.ok();
                    let gi_files = subst(gi_diff_r.stdout);
                    // An unreadable diff means we cannot show nothing global
                    // changed since the map: do not use the map.
                    if !gi_ok {
                        out(&cat(&[
                            b"affected-targets: could not diff the dependency map at ",
                            &map_commit[..12.min(map_commit.len())],
                            b" against the diff base (git diff failed) -- not used\n",
                        ]));
                    } else if is_global_impact(&gi_files) {
                        out(&cat(&[
                            b"affected-targets: a global-impact file changed since the dependency map at ",
                            &map_commit[..12.min(map_commit.len())],
                            b" -- not used\n",
                        ]));
                    } else {
                        plan_base = map_commit.clone();
                        out(&cat(&[
                            b"affected-targets: no dependency map for the diff base yet; using the one from ",
                            behind.to_string().as_bytes(),
                            b" commit(s) back (",
                            &map_commit[..12.min(map_commit.len())],
                            b") and treating everything changed since then as changed\n",
                        ]));
                    }
                }
            }
        }
    }

    // In the temp dir (the original used mktemp), never the checkout; removed on
    // every exit path (see `run` and `run_full_sweep`).
    let plan_err_file =
        shell_compat::mktemp_file(&cat(&[&shell_compat::tmpdir(), b"/plan-err.XXXXXX"]))
            .unwrap_or_default();
    if !plan_err_file.is_empty() {
        *PLAN_ERR.lock().unwrap() = Some(plan_err_file.clone());
    }

    let mut plan_args: Vec<Vec<u8>> = Vec::new();
    plan_args.push(cat(&[b"--base=", &plan_base]));
    plan_args.push(b"--head=HEAD".to_vec());
    plan_args.push(b"--format=json".to_vec());
    if !rdeps_map.is_empty() {
        plan_args.push(cat(&[b"--rdeps-map=", &rdeps_map]));
    }

    let plan_bin = env_or_empty("PLAN_BIN");
    let plan_start = std::time::Instant::now();
    let plan_output;

    if !plan_bin.is_empty() && is_executable_file(&plan_bin) {
        let mut cmd = Command::new(os(&plan_bin));
        for a in &plan_args {
            cmd.arg(os(a));
        }
        cmd.arg(os(&cat(&[
            b"--repo-root=",
            &shell_compat::path_bytes(&std::env::current_dir().unwrap_or_default()),
        ])));
        let r = capture(0, &mut cmd);
        let _ = std::fs::write(shell_compat::path(&plan_err_file), &r.stderr);
        plan_output = subst(r.stdout);
    } else {
        let mut cmd = Command::new("bazel");
        cmd.arg("run").arg("//tools/pipeline:plan").arg("--");
        for a in &plan_args {
            cmd.arg(os(a));
        }
        let r = capture(0, &mut cmd);
        let _ = std::fs::write(shell_compat::path(&plan_err_file), &r.stderr);
        plan_output = subst(r.stdout);
    }

    let plan_secs = plan_start.elapsed().as_secs();

    if plan_output.is_empty() {
        out(&cat(&[
            b"affected-targets: planner produced no plan after ",
            plan_secs.to_string().as_bytes(),
            b"s; last lines of its output:\n",
        ]));
        let tail_r = capture(
            0,
            Command::new("tail")
                .arg("-n")
                .arg("30")
                .arg(os(&plan_err_file)),
        );
        out(&subst(tail_r.stdout));
        out(b"\n");
        run_full_sweep(
            b"change detection plan failed -- fail-closed fallback",
            b"degraded",
            &bb_key,
        );
    }

    let is_docs_only = jq_str(&plan_output, ".is_docs_only // false");
    let is_full_sweep = jq_str(&plan_output, ".is_global_impact // false");
    let plan_source = jq_str(&plan_output, ".plan_source // \"\"");
    let targets = jq_lines(&plan_output, ".targets[]?");
    let affected_packages = jq_lines(&plan_output, ".affected_packages[]?");

    out(&cat(&[
        b"affected-targets: plan took ",
        plan_secs.to_string().as_bytes(),
        b"s (source: ",
        if plan_source.is_empty() {
            b"none" as &[u8]
        } else {
            &plan_source
        },
        b")\n",
    ]));

    // Show planner stderr lines about the dependency map.
    if let Ok(plan_err_content) = std::fs::read(shell_compat::path(&plan_err_file)) {
        let filtered = grep_ere_output(
            &plan_err_content,
            b"(no dependency map for|dependency map not used)",
        );
        if !filtered.is_empty() {
            out(&filtered);
            out(b"\n");
        }
    }

    let plan_source_note = jq_str(&plan_output, ".plan_source_note // empty");
    if !plan_source_note.is_empty() {
        out(&cat(&[b"affected-targets: ", &plan_source_note, b"\n"]));
    }

    if plan_source == b"rdeps-map" && plan_secs as i64 > plan_budget_sec {
        out(&cat(&[
            b"::warning title=affected-selection-slow::affected-targets: the plan used the dependency map but still took ",
            plan_secs.to_string().as_bytes(),
            b"s (budget ",
            plan_budget_sec.to_string().as_bytes(),
            b"s)\n",
        ]));
    }

    if is_docs_only == b"true" {
        out(b"::notice::affected-targets: all changed files are docs/gitops/markdown-only \xe2\x86\x92 nothing to build or test.\n");
        return 0;
    }

    if is_full_sweep == b"true" || targets.is_empty() {
        run_full_sweep(
            b"full sweep required by change detection plan",
            b"expected",
            &bb_key,
        );
    }

    let remote_config = cat(&[b"--config=remote"]);
    let remote_header = cat(&[b"--remote_header=x-buildbuddy-api-key=", &bb_key]);

    let mut final_targets = targets.clone();
    let mut test_args: Vec<Vec<u8>> = Vec::new();

    if plan_source == b"rdeps-map" {
        if affected_packages.is_empty() {
            run_full_sweep(
                b"dependency-map plan lists no changed packages",
                b"degraded",
                &bb_key,
            );
        }

        let mut pkg_set: Vec<Vec<u8>> = Vec::new();
        for p in &affected_packages {
            pkg_set.push(p.clone());
        }

        let mut kept: Vec<Vec<u8>> = Vec::new();
        for t in &targets {
            let label_pkg = if let Some(idx) = t.iter().position(|&b| b == b':') {
                cat(&[&t[..idx], b":all"])
            } else {
                cat(&[t.as_slice(), b":all"])
            };
            if pkg_set.iter().any(|p| *p == label_pkg) {
                continue;
            }
            kept.push(t.clone());
        }

        final_targets = kept;
        for p in &affected_packages {
            final_targets.push(p.clone());
        }

        test_args.push(b"--build_tests_only".to_vec());
    }

    out(&cat(&[
        b"affected-targets: executing ",
        final_targets.len().to_string().as_bytes(),
        b" affected test targets:\n",
    ]));
    for t in &final_targets {
        out(&cat(&[b"  ", t, b"\n"]));
    }

    // Every target here is named, and Bazel errors on a named target this runner can't build (a macOS-only test
    // on the Linux runner, e.g. Vitruvian Courier's gchat_test). Skip those as a //... sweep does; the macOS lane tests them.
    let mut cmd = Command::new("bazel");
    cmd.arg("test")
        .arg(os(&remote_config))
        .arg(os(&remote_header))
        .arg(SKIP_GO_MODULE_CACHE)
        .arg("--skip_incompatible_explicit_targets");
    if let Some(retry) = queue_retry() {
        cmd.arg(retry);
    }
    for a in &test_args {
        cmd.arg(os(a));
    }
    for t in &final_targets {
        cmd.arg(os(t));
    }
    let rc = status(0, &mut cmd, false);

    // Exit 4 is "built, but no test to run". When the affected tests are all
    // go-module-cache ones (a change to a Pulumi project alone), that is the
    // skip above doing its job: their presubmit units run them. Not a reason
    // to sweep //..., and not a failure.
    if rc == 4 && affected_tests_are_all_skipped_on_purpose(&final_targets) {
        out(b"::notice::affected-targets: the only affected tests are tagged go-module-cache (each runs in its own presubmit unit with the warm Go module cache) or quarantine (a flaky test being fixed, run nightly), so there is nothing to test here\n");
        return 0;
    }

    if rc == 4 && plan_source == b"rdeps-map" {
        run_full_sweep(
            b"no tests left in the changed packages",
            b"expected",
            &bb_key,
        );
    }

    rc
}
