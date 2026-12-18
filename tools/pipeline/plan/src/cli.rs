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

//! main.go: flags, the diff, the dependency map, the engine, and the output
//! formats.

use std::fs::OpenOptions;
use std::io::Write;
use std::time::Instant;

use serde::Serialize;
use unitfile::gocompat::exec::{eprint, print, Ctx};
use unitfile::gocompat::flag::{self, Flag, Value};
use unitfile::gocompat::json;
use unitfile::gocompat::oserr;

use crate::git::{self, DiffOptions, GitRevGraph};
use crate::query::{self, BazelQueryRunner};
use crate::{
    check_global_impact_in, earlier_map_base, is_docs_only, load_rdeps_map, peek_rdeps_map_commit,
    scope_widening, widening_for_scoped, widening_note, Engine, GoReach, MatrixEntry, QueryRunner,
    Widening,
};

fn flags() -> Vec<Flag> {
    let s = |name, usage, d: &str| Flag {
        name,
        usage,
        default: Value::Str(d.to_string()),
    };
    vec![
        s("base", "Base git commit/ref for diff comparison", ""),
        s("head", "Head git commit/ref (default: working tree)", ""),
        s("event", "GitHub event name (pull_request, merge_group, push)", ""),
        s("base-ref", "GitHub PR base_ref (e.g. main)", ""),
        s("base-sha", "GitHub merge_group base_sha", ""),
        s("before-rev", "GitHub push event.before SHA", ""),
        s("format", "Output format: json, targets, matrix, text, github-matrix", "json"),
        Flag {
            name: "output-github-matrix",
            usage: "Emit GitHub Actions step outputs to GITHUB_OUTPUT",
            default: Value::Bool(false),
        },
        s("output-file", "Write output to specific file path instead of stdout", ""),
        s("repo-root", "Path to repository workspace root", ""),
        Flag {
            name: "timeout-sec",
            usage: "Timeout in seconds for analysis and query execution",
            default: Value::Int(300),
        },
        s(
            "rdeps-map",
            "Dependency map for the diff base; used instead of a live query when valid (missing file = no map)",
            "",
        ),
        s(
            "emit-rdeps-map",
            "Compute the dependency map for HEAD, write it to this path, and exit",
            "",
        ),
        Flag {
            name: "rdeps-map-max-behind",
            usage: "Accept a dependency map from an ancestor of the diff base up to this many commits back, and plan against that ancestor instead (see EarlierMapBase)",
            default: Value::Int(0),
        },
    ]
}

fn degraded_hint(degraded: bool) -> &'static str {
    if degraded {
        " (could not determine what changed -- running everything, safe but wasteful)"
    } else {
        ""
    }
}

/// `time.Duration.String()` of a whole number of seconds.
fn duration_secs(total: u64) -> String {
    if total == 0 {
        return "0s".to_string();
    }
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}h{m}m{s}s")
    } else if m > 0 {
        format!("{m}m{s}s")
    } else {
        format!("{s}s")
    }
}

fn emit_rdeps_map(ctx: &Ctx, repo_root: &str, p: &str) -> i32 {
    let commit = git::rev_parse(ctx, repo_root, "HEAD");
    if commit.is_empty() {
        eprint("emit-rdeps-map: cannot resolve HEAD\n");
        return 1;
    }
    let start = Instant::now();
    let m = match query::build_rdeps_map(ctx, repo_root, &commit) {
        Ok(m) => m,
        Err(e) => {
            eprint(&format!("emit-rdeps-map: {e}\n"));
            return 1;
        }
    };
    let data = json::marshal(&m);
    if let Err((_, msg)) = write_file(p, data.as_bytes()) {
        eprint(&format!("emit-rdeps-map: write {p}: {msg}\n"));
        return 1;
    }
    // Duration.Round(time.Second): half rounds away from zero.
    let ms = start.elapsed().as_millis() as u64;
    let secs = (ms + 500) / 1000;
    print(&format!(
        "dependency map for {commit}: {} packages, {} with dependent tests, {} bytes, {}\n",
        m.packages.as_ref().map(|p| p.len()).unwrap_or(0),
        m.tests.as_ref().map(|t| t.len()).unwrap_or(0),
        data.len(),
        duration_secs(secs)
    ));
    0
}

/// `os.WriteFile(p, data, 0o644)`.
fn write_file(p: &str, data: &[u8]) -> Result<(), (std::io::Error, String)> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o644)
        .open(p)
        .map_err(|e| {
            let m = oserr::path_err("open", p, &e);
            (e, m)
        })?;
    f.write_all(data).map_err(|e| {
        let m = oserr::path_err("write", p, &e);
        (e, m)
    })
}

#[derive(Serialize)]
struct Include<'a> {
    include: &'a [MatrixEntry],
}

/// The planner's main: returns the exit code.
pub fn main_with(args: Vec<String>) -> i32 {
    let prog = args.first().cloned().unwrap_or_default();
    let defs = flags();
    let f = match flag::parse(&prog, &defs, &args[1.min(args.len())..]) {
        Ok(f) => f,
        Err(e) => {
            eprint(&e.stderr);
            return e.code;
        }
    };

    let mut repo_root = f.str("repo-root");
    if repo_root.is_empty() {
        match std::env::var("BUILD_WORKSPACE_DIRECTORY") {
            Ok(ws) if !ws.is_empty() => repo_root = ws,
            _ => match std::env::current_dir() {
                Ok(d) => repo_root = d.to_string_lossy().into_owned(),
                Err(e) => {
                    eprint(&format!(
                        "failed to get current working directory: {}\n",
                        oserr::path_err("getwd", ".", &e)
                    ));
                    return 1;
                }
            },
        }
    }

    let ctx = Ctx::with_timeout_secs(f.int("timeout-sec"));

    let emit = f.str("emit-rdeps-map");
    if !emit.is_empty() {
        return emit_rdeps_map(&ctx, &repo_root, &emit);
    }

    let diff_opts = DiffOptions {
        repo_root: repo_root.clone(),
        base: f.str("base"),
        head: f.str("head"),
        base_ref: f.str("base-ref"),
        base_sha: f.str("base-sha"),
        before_rev: f.str("before-rev"),
        event: f.str("event"),
    };

    let (res, mut base_rev) = git::extract_changed_files(&ctx, &diff_opts);
    let diff_ok = res.is_ok();
    let mut changed_files = match res {
        Ok(files) => files,
        Err(e) => {
            eprint(&format!(
                "warning: extract changed files error ({e}), falling back to full sweep\n"
            ));
            base_rev = "unknown".to_string();
            vec!["MODULE.bazel".to_string()]
        }
    };

    let rdeps_map_path = f.str("rdeps-map");
    let max_behind = f.int("rdeps-map-max-behind");
    let runner = BazelQueryRunner { ctx: &ctx };
    // Set when the plan moves back to an older map's commit: the change's own
    // files and base, for when that map turns out not to answer.
    let mut own_change: Option<(Vec<String>, String)> = None;
    if diff_ok {
        let (files, rev, own, why) = plan_against_older_map(
            &ctx,
            &runner,
            &diff_opts,
            &rdeps_map_path,
            max_behind,
            changed_files,
            base_rev,
        );
        (changed_files, base_rev, own_change) = (files, rev, own);
        if !why.is_empty() {
            eprint(&format!("{why}\n"));
        }
    }

    let mut engine = Engine::new(&repo_root, &runner);
    if !rdeps_map_path.is_empty() {
        let want = git::rev_parse(&ctx, &repo_root, &base_rev);
        match load_rdeps_map(&rdeps_map_path, &want) {
            Err(e) => eprint(&format!(
                "dependency map not used ({e}); falling back to the live query\n"
            )),
            Ok(None) => {
                eprint("no dependency map for this diff base; falling back to the live query\n")
            }
            Ok(Some(m)) => engine.rdeps_map = Some(m),
        }
    }
    ((changed_files, base_rev), engine.own_change) = settle_widening(
        (changed_files, base_rev),
        own_change,
        engine.rdeps_map.is_some(),
    );

    let head = f.str("head");
    let p = match engine.compute_plan(changed_files, &base_rev, &head) {
        Ok(p) => p,
        Err(e) => {
            eprint(&format!("error computing plan: {e}\n"));
            return 1;
        }
    };

    let format = f.str("format");
    if f.bool("output-github-matrix") || format == "github-matrix" {
        let matrix_json = json::marshal(&p.matrix);
        let tf = |b: bool| if b { "true" } else { "false" };
        let has_units = tf(!p.matrix.is_empty());
        let lines = format!(
            "matrix={matrix_json}\nhas_units={has_units}\ndocs_only={}\naffected_count={}\nis_global_impact={}\nis_degraded={}\n",
            tf(p.is_docs_only),
            p.matrix.len(),
            tf(p.is_global_impact),
            tf(p.is_degraded)
        );
        if let Ok(gh_out) = std::env::var("GITHUB_OUTPUT") {
            if !gh_out.is_empty() {
                use std::os::unix::fs::OpenOptionsExt;
                if let Ok(mut fh) = OpenOptions::new()
                    .append(true)
                    .create(true)
                    .mode(0o644)
                    .open(&gh_out)
                {
                    // One write per line, as the Go planner does.
                    for l in lines.split_inclusive('\n') {
                        let _ = fh.write_all(l.as_bytes());
                    }
                }
            }
        }
        print(&lines);
        print(&format!("plan_source={}\n", p.plan_source));
        if !p.plan_source_note.is_empty() {
            eprint(&format!("note: {}\n", p.plan_source_note));
        }
        if p.is_degraded {
            eprint(&format!("::warning title=Affected-target analysis degraded::Could not determine what changed, so every pipeline unit will run. This is safe but wasteful. Reason: {}\n", p.sweep_reason));
        }
        return 0;
    }

    let output = match format.as_str() {
        "targets" => {
            let t = p.targets.clone().unwrap_or_default().join("\n");
            if t.is_empty() {
                t
            } else {
                t + "\n"
            }
        }
        "matrix" => json::marshal_indent(&Include { include: &p.matrix }) + "\n",
        "text" => {
            let persona = p.persona.map(|x| x.as_str()).unwrap_or("");
            let operation = p.operation.map(|x| x.as_str()).unwrap_or("");
            let mut sb = String::new();
            sb.push_str("========================================================\n");
            sb.push_str("            Smart Pipeline Execution Plan               \n");
            sb.push_str("========================================================\n");
            sb.push_str(&format!("Base Revision:      {}\n", p.base_rev));
            sb.push_str(&format!("Persona:            {persona}\n"));
            sb.push_str(&format!("Operation:          {operation}\n"));
            sb.push_str(&format!("Docs-Only:          {}\n", p.is_docs_only));
            sb.push_str(&format!(
                "Global Impact:      {} ({})\n",
                p.is_global_impact, p.sweep_reason
            ));
            sb.push_str(&format!(
                "Degraded:           {}{}\n",
                p.is_degraded,
                degraded_hint(p.is_degraded)
            ));
            sb.push_str(&format!(
                "Changed Files:      {}\n",
                p.changed_files.as_ref().map(|v| v.len()).unwrap_or(0)
            ));
            sb.push_str(&format!(
                "Affected Packages:  {}\n",
                p.affected_packages.as_ref().map(|v| v.len()).unwrap_or(0)
            ));
            sb.push_str(&format!(
                "Affected Targets:   {}\n",
                p.targets.as_ref().map(|v| v.len()).unwrap_or(0)
            ));
            sb.push_str(&format!("Pipeline Units:     {}\n", p.matrix.len()));
            sb.push_str(&format!("Duration:           {} ms\n", p.duration_ms));
            sb.push_str("========================================================\n");
            sb
        }
        _ => json::marshal_indent(&p) + "\n",
    };

    let out_file = f.str("output-file");
    if !out_file.is_empty() {
        if let Err((_, msg)) = write_file(&out_file, output.as_bytes()) {
            eprint(&format!("failed to write output file: {msg}\n"));
            return 1;
        }
    } else {
        print(&output);
    }
    0
}

/// What to plan once the dependency map has loaded, or failed to: the files
/// and base to hand compute_plan, and the change's own files and base for the
/// engine to fall back to. `planned` is the diff as it stands, widened back to
/// the map's commit when `own` is set. A widening only helps a map that loaded;
/// without one, the live query plans the change's own files.
pub fn settle_widening(
    planned: (Vec<String>, String),
    own: Option<(Vec<String>, String)>,
    map_loaded: bool,
) -> ((Vec<String>, String), Option<(Vec<String>, String)>) {
    match own {
        Some(own) if map_loaded => (planned, Some(own)),
        Some(own) => (own, None),
        None => (planned, None),
    }
}

/// When the dependency map is for an older commit than the diff base, whether
/// to plan against it and with which files (#2841, #5735). Returns the files
/// and base to plan, the change's own files and base when they differ from
/// those (for the engine to fall back to if the map cannot answer), and what
/// was decided, for the log ("" when there was nothing to decide).
///
/// The map lists the tests that reach each package, which only the build
/// graph decides. So when the commits in between changed no file that shapes
/// the graph, the old map answers for this change exactly as a map of the
/// diff base would, and the plan is the change's own files: a queue entry no
/// longer runs the tests of the entries ahead of it. Only when they did does
/// the plan take in more: the packages whose rules they can have rewritten
/// (BUILD files they changed, and the BUILD files that load a .bzl file they
/// changed), or, for a change no file list bounds (a lockfile, a .bzl that
/// MODULE.bazel loads), everything since the map. Of the packages whose
/// BUILD file changed in between, it keeps only those with a target that
/// reaches this change at the head, which one bounded `bazel query` (through
/// `runner`) tells; when that cannot be told, all of them (see
/// query::scope_widening).
pub fn plan_against_older_map(
    ctx: &Ctx,
    runner: &dyn QueryRunner,
    diff: &DiffOptions,
    rdeps_map_path: &str,
    max_behind: i64,
    changed_files: Vec<String>,
    base_rev: String,
) -> (Vec<String>, String, Option<(Vec<String>, String)>, String) {
    let unchanged = |files, rev, why| (files, rev, None, why);
    if rdeps_map_path.is_empty() || max_behind <= 0 || is_docs_only(&changed_files) {
        return unchanged(changed_files, base_rev, String::new());
    }
    if check_global_impact_in(&diff.repo_root, &changed_files).0 {
        return unchanged(changed_files, base_rev, String::new());
    }
    let map_commit = peek_rdeps_map_commit(rdeps_map_path);
    let base_commit = git::rev_parse(ctx, &diff.repo_root, &base_rev);
    if map_commit.is_empty() || base_commit.is_empty() || map_commit == base_commit {
        return unchanged(changed_files, base_rev, String::new());
    }
    let graph = GitRevGraph {
        root: diff.repo_root.clone(),
        ctx,
    };
    let (ok, note, between) = earlier_map_base(&graph, &map_commit, &base_commit, max_behind);
    if !ok {
        return unchanged(changed_files, base_rev, note);
    }
    // Who loads a changed .bzl, and what MODULE.bazel reads: at the base and
    // at the head, since a package that loads a changed macro at either end
    // can have had its rules rewritten by it.
    let head = if diff.head.is_empty() {
        "HEAD"
    } else {
        diff.head.as_str()
    };
    let trees: Result<Vec<_>, String> = [base_commit.as_str(), head]
        .iter()
        .map(|rev| git::build_files_at(ctx, &diff.repo_root, rev))
        .collect();
    // What the map says Go dependencies reach, to leave out the users of a
    // changed Go lockfile when no new path through Go reaches the plan.
    // (The map is small, 0.2 MB, so reading it again here costs little.) A
    // Go lockfile in between that replaces a module with a directory of this
    // repository makes a repository the map never saw: the broad way then.
    let go_reach = match load_rdeps_map(rdeps_map_path, &map_commit) {
        Ok(m) => m.and_then(|m| m.go_deps_reach),
        Err(e) => {
            eprint(&format!(
                "note: Go lockfile users planned the broad way (dependency map not read: {e})\n"
            ));
            None
        }
    };
    let local_replace = || {
        between
            .iter()
            .filter(|f| matches!(f.rsplit('/').next(), Some("go.mod" | "go.work")))
            .any(|f| {
                [base_commit.as_str(), head].iter().any(|rev| {
                    match git::file_at(ctx, &diff.repo_root, rev, f) {
                        Ok(Some(c)) => query::has_local_replace(&c),
                        Ok(None) => false,
                        Err(_) => true,
                    }
                })
            })
    };
    let go_reach = go_reach.filter(|_| !local_replace());
    let (widening, go_skipped, prunable) = match trees {
        Ok(trees) => widening_for_scoped(
            &between,
            &trees,
            go_reach.as_deref().map(|reach| GoReach {
                reach,
                own: &changed_files,
            }),
        ),
        Err(e) => (
            Widening::Full(format!("the build files could not be read ({e})")),
            false,
            Vec::new(),
        ),
    };
    let mut why = format!("{note}; {}", widening_note(&widening));
    if go_skipped {
        why.push_str(", leaving out the packages that use a changed Go lockfile's dependencies, since no Go dependency reaches what is planned");
    }
    let (planned, rev) = match widening {
        Widening::RootRewritten(what) => {
            // As earlier_map_base does for a root config file that changed
            // in between: the live query plans this change at the head.
            let short = &map_commit[..map_commit.len().min(12)];
            let why = format!("dependency map not used (since {short}, {what})");
            return unchanged(changed_files, base_rev, why);
        }
        Widening::None => (changed_files.clone(), map_commit),
        Widening::BuildFiles(build) => {
            // Of the packages whose BUILD file changed in between, only those
            // with a target that reaches this change at the head (#6852
            // follow-up; see query::scope_widening).
            let scoped = if prunable.is_empty() {
                query::Scoped {
                    files: build,
                    note: String::new(),
                }
            } else {
                match working_tree_is(ctx, &diff.repo_root, head) {
                    Ok(()) => {
                        scope_widening(runner, &diff.repo_root, build, &prunable, &changed_files)
                    }
                    Err(why) => query::Scoped {
                        files: build,
                        note: format!("; it keeps every one of them, since {why}"),
                    },
                }
            };
            why.push_str(&scoped.note);
            let mut files = changed_files.clone();
            files.extend(scoped.files);
            files.sort();
            files.dedup();
            (files, map_commit)
        }
        Widening::Full(_) => {
            // As before: the diff from the map's commit. (On a pull_request
            // merge checkout the base resolves to HEAD^1 whatever is asked,
            // so the map does not load and the change's own files are
            // planned live.)
            let mut widened = diff.clone();
            widened.base = map_commit.clone();
            match git::extract_changed_files(ctx, &widened) {
                (Ok(files), rev) => (files, rev),
                (Err(werr), _) => {
                    let why = format!(
                        "dependency map not used (cannot diff against {map_commit}: {werr})"
                    );
                    return unchanged(changed_files, base_rev, why);
                }
            }
        }
    };
    (planned, rev, Some((changed_files, base_rev)), why)
}

/// Ok when the working tree is checked out at `head`, which is where a
/// bazel query reads the graph, with no uncommitted BUILD or .bzl edit
/// (the query would read the edit, not the head); Err says why not.
fn working_tree_is(ctx: &Ctx, repo_root: &str, head: &str) -> Result<(), String> {
    let at = git::rev_parse(ctx, repo_root, "HEAD");
    let want = git::rev_parse(ctx, repo_root, head);
    if at.is_empty() || at != want {
        return Err(format!(
            "the working tree is not at the head ({}), where the query would read the graph",
            if want.is_empty() { head } else { &want }
        ));
    }
    match git::dirty_build_files(ctx, repo_root) {
        Ok(dirty) if dirty.is_empty() => Ok(()),
        Ok(dirty) => Err(format!(
            "the working tree has uncommitted BUILD or .bzl changes ({}), which the query would read instead of the head",
            dirty.lines().take(3).map(str::trim).collect::<Vec<_>>().join(", ")
        )),
        Err(e) => Err(format!(
            "whether the working tree has uncommitted BUILD or .bzl changes could not be told ({e})"
        )),
    }
}
