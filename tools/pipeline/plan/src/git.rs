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

//! The git side: which files changed (diff.go), resolving a revision, and
//! the bit of history the earlier-map rule needs (main.go's gitRevGraph).

use unitfile::gocompat::exec::{self, Cmd, Ctx, Io};

use crate::RevGraph;

/// Parameters for the diff.
#[derive(Clone, Default)]
pub struct DiffOptions {
    pub repo_root: String,
    pub base: String,
    pub head: String,
    pub base_ref: String,
    pub base_sha: String,
    pub before_rev: String,
    pub event: String,
}

fn git_cmd(dir: &str, args: &[&str]) -> Cmd {
    let mut c = Cmd::new("git", args);
    c.dir = dir.to_string();
    c
}

/// A file's content at `rev`: None when the file is not there, Err when it
/// cannot be read.
pub fn file_at(ctx: &Ctx, root: &str, rev: &str, path: &str) -> Result<Option<String>, String> {
    let mut c = git_cmd(root, &["cat-file", "blob", &format!("{rev}:{path}")]);
    c.stdout = Io::Capture;
    c.stderr = Io::Capture;
    let (r, out) = exec::run(&c, ctx);
    if r.is_ok() {
        return Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()));
    }
    let mut ls = git_cmd(root, &["ls-tree", "--name-only", rev, "--", path]);
    ls.stdout = Io::Capture;
    ls.stderr = Io::Capture;
    match exec::run(&ls, ctx) {
        (Ok(_), o) if o.stdout.is_empty() => Ok(None),
        _ => Err(format!(
            "cannot read {path} at {rev}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

/// `git merge-base <reference> HEAD`, trimmed, or None.
fn merge_base(ctx: &Ctx, dir: &str, reference: &str) -> Option<String> {
    let mut c = git_cmd(dir, &["merge-base", reference, "HEAD"]);
    c.stdout = Io::Capture;
    let (r, out) = exec::run(&c, ctx);
    if r.is_ok() {
        let base = exec::trim_space(&out.stdout);
        if !base.is_empty() {
            return Some(base);
        }
    }
    None
}

/// The base revision to diff against.
pub fn resolve_diff_base(ctx: &Ctx, o: &DiffOptions) -> String {
    if o.event == "pull_request" && (o.head.is_empty() || o.head == "HEAD") {
        // On a pull_request checkout of refs/pull/<N>/merge, HEAD is a synthetic
        // merge commit whose first parent (HEAD^1) is the current base branch tip
        // and whose second parent (HEAD^2) is the PR head. Because
        // github.event.pull_request.base.sha (--base) can lag behind HEAD^1
        // whenever main advances after the PR was opened, diffing a stale base.sha
        // against the merge commit HEAD would include every commit that landed on
        // main since the PR opened. Prefer HEAD^1 when HEAD is a merge commit.
        if !rev_parse(ctx, &o.repo_root, "HEAD^2").is_empty() {
            let p1 = rev_parse(ctx, &o.repo_root, "HEAD^1");
            if !p1.is_empty() {
                return p1;
            }
        }
    }
    if !o.base.is_empty() {
        return o.base.clone();
    }
    if !o.before_rev.is_empty() {
        return o.before_rev.clone();
    }
    if !o.base_sha.is_empty() {
        return o.base_sha.clone();
    }
    if !o.base_ref.is_empty() {
        let reference = format!("origin/{}", o.base_ref);
        return merge_base(ctx, &o.repo_root, &reference).unwrap_or(reference);
    }
    merge_base(ctx, &o.repo_root, "origin/main").unwrap_or_else(|| "HEAD~1".to_string())
}

/// `git diff --name-only` against the resolved base: the files, and the base.
pub fn extract_changed_files(ctx: &Ctx, o: &DiffOptions) -> (Result<Vec<String>, String>, String) {
    let base = resolve_diff_base(ctx, o);
    // --no-renames: a moved file is a delete and an add, so the package it
    // left counts as changed too, whatever the user's diff.renames says.
    let mut args: Vec<&str> = vec!["diff", "--name-only", "--no-renames", &base];
    if !o.head.is_empty() {
        args.push(&o.head);
    }
    args.push("--");
    let mut c = git_cmd(&o.repo_root, &args);
    c.stdout = Io::Capture;
    c.stderr = Io::Capture;
    let (r, out) = exec::run(&c, ctx);
    if let Err(e) = r {
        return (
            Err(format!(
                "git diff failed ({}): {e}: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr)
            )),
            base,
        );
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let files = exec::go_trim(&text)
        .split('\n')
        .map(exec::go_trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    (Ok(files), base)
}

/// `cmd.Output()` for git in dir: trimmed stdout, or the error text.
fn git_output(ctx: &Ctx, dir: &str, args: &[&str]) -> Result<String, String> {
    let mut c = git_cmd(dir, args);
    c.stdout = Io::Capture;
    c.stderr = Io::Capture;
    let (r, out) = exec::run(&c, ctx);
    match r {
        Ok(()) => Ok(exec::trim_space(&out.stdout)),
        Err(e) => Err(e.to_string()),
    }
}

/// The BUILD, BUILD.bazel and .bzl files with uncommitted changes in the
/// working tree (tracked or not), as `git status --porcelain` lists them:
/// "" when there are none. Only those, as the rest of a checkout may be
/// dirty for reasons that do not touch the build graph (presubmit leaves
/// MODULE.bazel.lock modified).
pub fn dirty_build_files(ctx: &Ctx, repo_root: &str) -> Result<String, String> {
    git_output(
        ctx,
        repo_root,
        &[
            "status",
            "--porcelain",
            "--",
            "*BUILD",
            "*BUILD.bazel",
            "*.bzl",
        ],
    )
}

/// Resolves rev to a full commit SHA, or "".
pub fn rev_parse(ctx: &Ctx, repo_root: &str, rev: &str) -> String {
    let spec = format!("{rev}^{{commit}}");
    git_output(ctx, repo_root, &["rev-parse", "--verify", "--quiet", &spec]).unwrap_or_default()
}

/// Answers [`RevGraph`] from the repository at `root`.
pub struct GitRevGraph<'a> {
    pub root: String,
    pub ctx: &'a Ctx,
}

impl RevGraph for GitRevGraph<'_> {
    fn is_ancestor(&self, older: &str, newer: &str) -> bool {
        git_output(
            self.ctx,
            &self.root,
            &["merge-base", "--is-ancestor", older, newer],
        )
        .is_ok()
    }

    fn commits_between(&self, older: &str, newer: &str) -> Result<i64, String> {
        let range = format!("{older}..{newer}");
        let out = git_output(self.ctx, &self.root, &["rev-list", "--count", &range])?;
        // strconv.Atoi
        let ok = !out.is_empty()
            && out
                .strip_prefix(['+', '-'])
                .unwrap_or(&out)
                .bytes()
                .all(|c| c.is_ascii_digit())
            && out.len() > usize::from(out.starts_with(['+', '-']));
        match (ok, out.parse::<i64>()) {
            (true, Ok(n)) => Ok(n),
            (true, Err(_)) => Err(format!(
                "strconv.Atoi: parsing {}: value out of range",
                unitfile::gocompat::quote::quote(&out)
            )),
            _ => Err(format!(
                "strconv.Atoi: parsing {}: invalid syntax",
                unitfile::gocompat::quote::quote(&out)
            )),
        }
    }

    fn changed_files(&self, older: &str, newer: &str) -> Result<Vec<String>, String> {
        let out = git_output(
            self.ctx,
            &self.root,
            &["diff", "--name-only", "--no-renames", older, newer, "--"],
        )?;
        Ok(crate::query::non_empty_lines(&out))
    }
}

/// Whether a path is one the build graph is read from: a BUILD file, a .bzl
/// file, or MODULE.bazel.
pub fn is_build_graph_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == "BUILD" || name == "BUILD.bazel" || name.ends_with(".bzl") || path == "MODULE.bazel"
}

/// Whether a path is a Cargo manifest: read with the build files, for the
/// path dependencies that tie one crate hub's workspace to another's crates.
fn is_cargo_manifest(path: &str) -> bool {
    path.rsplit('/').next() == Some("Cargo.toml")
}

/// Every BUILD, BUILD.bazel and .bzl file, every Cargo.toml, MODULE.bazel, and the other files
/// MODULE.bazel names (patches, say, but not lockfiles), at a commit, as
/// (path, content). Read from git, not the checkout, so it works for any
/// commit. An empty BUILD file is listed too: it still makes a package.
pub fn build_files_at(ctx: &Ctx, root: &str, rev: &str) -> Result<Vec<(String, String)>, String> {
    // -z: paths as they are, never quoted; -l: sizes, to tell an empty file
    // from one the grep below did not return.
    let mut c = git_cmd(root, &["ls-tree", "-r", "-z", "-l", "--full-tree", rev]);
    c.stdout = Io::Capture;
    c.stderr = Io::Capture;
    let (r, out) = exec::run(&c, ctx);
    if let Err(e) = r {
        return Err(format!(
            "cannot list the files at {rev}: {e}: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let listing = String::from_utf8_lossy(&out.stdout).into_owned();
    // "<mode> <type> <sha> <size>\t<path>"
    let mut sizes: std::collections::BTreeMap<String, bool> = std::collections::BTreeMap::new();
    // Every file's mode, for the files MODULE.bazel names.
    let mut modes: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    for entry in listing.split('\0') {
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        if meta.split_whitespace().nth(1) == Some("blob") {
            modes.insert(path, meta.split_whitespace().next().unwrap_or(""));
        }
        if (is_build_graph_file(path) || is_cargo_manifest(path))
            && meta.split_whitespace().nth(1) == Some("blob")
        {
            // A symlink's blob is its target's path, not the file Bazel
            // reads: who it loads cannot be told from it.
            if meta.starts_with("120000") {
                return Err(format!("{path} is a symlink at {rev}"));
            }
            let empty = meta.split_whitespace().nth(3) == Some("0");
            sizes.insert(path.to_string(), empty);
        }
    }
    let mut files: std::collections::BTreeMap<String, String> =
        sizes.keys().map(|p| (p.clone(), String::new())).collect();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    // One `git grep` for every line of every such file: "<rev>:<path>\0<line>".
    // -a: a file git thinks binary is still read.
    let mut c = git_cmd(
        root,
        &[
            "-c",
            "core.quotePath=false",
            "grep",
            "-a",
            "--full-name",
            "--null",
            "--no-color",
            "-e",
            "",
            rev,
            "--",
            ":(glob)**/BUILD",
            ":(glob)**/BUILD.bazel",
            ":(glob)**/*.bzl",
            ":(glob)**/Cargo.toml",
            "MODULE.bazel",
        ],
    );
    c.stdout = Io::Capture;
    c.stderr = Io::Capture;
    let (r, out) = exec::run(&c, ctx);
    // Exit 1 is "no line matched": every file is empty.
    if let Err(e) = r {
        if !out.stdout.is_empty() || !out.stderr.is_empty() {
            return Err(format!(
                "cannot read the build files at {rev}: {e}: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }
    let prefix = format!("{rev}:");
    for line in String::from_utf8_lossy(&out.stdout).split('\n') {
        let Some((name, text)) = line.split_once('\0') else {
            continue;
        };
        let path = name.strip_prefix(&prefix).unwrap_or(name);
        if let Some(content) = files.get_mut(path) {
            content.push_str(text);
            content.push('\n');
        }
    }
    // A file with content the grep did not return (a name it wrote some
    // other way, a newline in a line it split): read it on its own.
    for (path, content) in files.iter_mut() {
        if content.is_empty() && sizes.get(path) == Some(&false) {
            let spec = format!("{rev}:{path}");
            let mut c = git_cmd(root, &["cat-file", "blob", &spec]);
            c.stdout = Io::Capture;
            c.stderr = Io::Capture;
            let (r, out) = exec::run(&c, ctx);
            if let Err(e) = r {
                return Err(format!(
                    "cannot read {path} at {rev}: {e}: {}",
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
            *content = String::from_utf8_lossy(&out.stdout).into_owned();
        }
    }
    // The files MODULE.bazel names that are not build files: what they say
    // (a patch's BUILD lines, say) is part of the graph too. A label that
    // names a target, not a file, matches no path and is passed over.
    let tree: Vec<(String, String)> = files.iter().map(|(p, c)| (p.clone(), c.clone())).collect();
    for path in crate::query::module_named_files(&tree) {
        if files.contains_key(&path) || crate::query::is_lockfile(&path) {
            continue;
        }
        let Some(mode) = modes.get(path.as_str()) else {
            continue;
        };
        if *mode == "120000" {
            return Err(format!("{path} is a symlink at {rev}"));
        }
        let spec = format!("{rev}:{path}");
        let mut c = git_cmd(root, &["cat-file", "blob", &spec]);
        c.stdout = Io::Capture;
        c.stderr = Io::Capture;
        let (r, out) = exec::run(&c, ctx);
        if let Err(e) = r {
            return Err(format!(
                "cannot read {path} at {rev}: {e}: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        files.insert(path, String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Ok(files.into_iter().collect())
}
