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

//! Shared upstream-tracking engine for vendored or copied Git repositories.
//!
//! Compares a repo-relative local directory against a pinned upstream commit
//! recorded in `local-changes.tsv`, detects unlisted or stale differences,
//! emits Markdown status summaries for daily upstream-watch workflows, and
//! performs three-way merges (`git merge-file`) when syncing upstream forward.
//!
//! Standard library only (zero third-party crates).

pub mod build_config;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub const KINDS: &[&str] = &["added", "modified", "deleted"];
pub const COLUMNS: &[&str] = &["path", "change", "why"];
pub const HEADER_MAX_LINES: usize = 25;

static OPENERS: &[&[u8]] = &[b"/**", b"/*", b"<!--"];
static CLOSERS: &[&[u8]] = &[b"*/", b"-->"];

#[derive(Debug)]
pub struct ToolError(pub String);

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ToolError {}

// --- Configuration ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchHint {
    pub prefix: String,
    pub exclude_prefixes: Vec<String>,
    pub message: String,
}

impl WatchHint {
    pub fn matches(&self, path: &str) -> bool {
        if !path_matches_prefix(path, &self.prefix) {
            return false;
        }
        !self
            .exclude_prefixes
            .iter()
            .any(|ex| path_matches_prefix(path, ex))
    }
}

fn path_matches_prefix(path: &str, prefix: &str) -> bool {
    if prefix.is_empty() {
        return false;
    }
    if prefix.ends_with('/') {
        path.starts_with(prefix)
    } else {
        path == prefix
            || (path.len() > prefix.len()
                && path.starts_with(prefix)
                && path.as_bytes()[prefix.len()] == b'/')
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub upstream_name: String,
    pub upstream_url: String,
    pub upstream_branch: String,
    pub local_dir: String,
    pub changes_file: String,
    pub sync_doc: String,
    pub bazel_target: String,
    pub cache_slug: String,
    pub strip_mit_header: bool,
    pub watch_hints: Vec<WatchHint>,
}

impl Config {
    pub fn normalized_local_dir(&self) -> &str {
        self.local_dir.trim_end_matches('/')
    }

    pub fn parse_watch_hints(encoded: &str) -> Vec<WatchHint> {
        let mut hints = Vec::new();
        for line in encoded.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.splitn(3, '\t').collect();
            if parts.len() != 3 {
                continue;
            }
            let exclude_prefixes = parts[1]
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            hints.push(WatchHint {
                prefix: parts[0].to_string(),
                exclude_prefixes,
                message: parts[2].to_string(),
            });
        }
        hints
    }
}

fn short_sha(sha: &str, len: usize) -> &str {
    if sha.len() >= len {
        &sha[..len]
    } else {
        sha
    }
}

// --- MIT header stripping/rejoining (for whole-repo copies with //tools/license:add) ---

fn header_re(line: &[u8]) -> bool {
    let pat = b"Copyright (c) ";
    let suf = b"VitruvianSoftware";
    if let Some(pos) = line.windows(pat.len()).position(|w| w == pat) {
        let after = &line[pos + pat.len()..];
        let digit_end = after
            .iter()
            .position(|&b| !b.is_ascii_digit())
            .unwrap_or(after.len());
        if digit_end >= 4 {
            let rest = &after[digit_end..];
            if rest.len() >= suf.len() + 1 && rest[0] == b' ' && &rest[1..1 + suf.len()] == &suf[..]
            {
                return true;
            }
        }
    }
    false
}

fn trim_bytes(mut s: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = s.split_first() {
        if first.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = s.split_last() {
        if last.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    s
}

fn split_lines_keep(data: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, &b) in data.iter().enumerate() {
        if b == b'\n' {
            lines.push(&data[start..=i]);
            start = i + 1;
        }
    }
    if start < data.len() {
        lines.push(&data[start..]);
    }
    lines
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitResult {
    pub body: Vec<u8>,
    pub header: Vec<u8>,
    pub line: usize,
}

pub fn split_header_owned(data: &[u8]) -> SplitResult {
    let lines = split_lines_keep(data);
    let k_found = (0..std::cmp::min(lines.len(), 4)).find(|&k| header_re(lines[k]));
    let Some(k) = k_found else {
        return SplitResult {
            body: data.to_vec(),
            header: Vec::new(),
            line: 0,
        };
    };
    let start = if k > 0 && OPENERS.contains(&trim_bytes(lines[k - 1])) {
        k - 1
    } else {
        k
    };
    let mut end = k + 1;
    let limit = std::cmp::min(lines.len(), k + HEADER_MAX_LINES);
    while end < limit && !lines[end].windows(9).any(|w| w == b"SOFTWARE.") {
        end += 1;
    }
    if end >= limit {
        return SplitResult {
            body: data.to_vec(),
            header: Vec::new(),
            line: 0,
        };
    }
    end += 1;
    if end < lines.len() && CLOSERS.contains(&trim_bytes(lines[end])) {
        end += 1;
    }
    if end < lines.len() && trim_bytes(lines[end]).is_empty() {
        end += 1;
    }
    let mut body = Vec::new();
    for l in &lines[..start] {
        body.extend_from_slice(l);
    }
    for l in &lines[end..] {
        body.extend_from_slice(l);
    }
    let mut header = Vec::new();
    for l in &lines[start..end] {
        header.extend_from_slice(l);
    }
    SplitResult {
        body,
        header,
        line: start,
    }
}

pub fn join_header(body: &[u8], header: &[u8], line: usize) -> Vec<u8> {
    if header.is_empty() {
        return body.to_vec();
    }
    let lines = split_lines_keep(body);
    let mut result = Vec::new();
    for l in lines.iter().take(line) {
        result.extend_from_slice(l);
    }
    result.extend_from_slice(header);
    for l in lines.iter().skip(line) {
        result.extend_from_slice(l);
    }
    result
}

// --- Git blob SHA-1 and binary check ---

pub fn blob_id(data: &[u8]) -> String {
    let header = format!("blob {}\0", data.len());
    let mut full = Vec::with_capacity(header.len() + data.len());
    full.extend_from_slice(header.as_bytes());
    full.extend_from_slice(data);
    sha1_hex(&full)
}

fn sha1_hex(data: &[u8]) -> String {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }
    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

pub fn is_binary(data: &[u8]) -> bool {
    let limit = std::cmp::min(data.len(), 8000);
    data[..limit].contains(&0)
}

// --- Row / Changes (local-changes.tsv) ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub path: String,
    pub change: String,
    pub why: String,
    pub line: usize,
}

impl Row {
    pub fn is_prefix(&self) -> bool {
        self.path.ends_with('/')
    }

    pub fn covers(&self, path: &str) -> bool {
        if self.is_prefix() {
            path.starts_with(&self.path)
        } else {
            path == self.path
        }
    }
}

#[derive(Debug)]
pub struct Changes {
    pub path: PathBuf,
    pub base: String,
    pub tree: String,
    pub rows: Vec<Row>,
}

impl Changes {
    pub fn load(path: &Path) -> Result<Self, ToolError> {
        let text = fs::read_to_string(path)
            .map_err(|e| ToolError(format!("{}: {}", path.display(), e)))?;
        let mut base: Option<String> = None;
        let mut tree: Option<String> = None;
        let mut rows = Vec::new();
        for (idx, raw) in text.lines().enumerate() {
            let line_no = idx + 1;
            if let Some(rest) = raw.strip_prefix("# base\t") {
                let fields: Vec<&str> = rest.split('\t').collect();
                if fields.len() != 3 || fields[1] != "tree" {
                    return Err(ToolError(format!(
                        "{}:{}: base line is `# base<TAB>sha<TAB>tree<TAB>tree`",
                        path.display(),
                        line_no
                    )));
                }
                base = Some(fields[0].to_string());
                tree = Some(fields[2].to_string());
                continue;
            }
            if raw.trim().is_empty() || raw.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = raw.split('\t').collect();
            if fields.len() != COLUMNS.len() {
                return Err(ToolError(format!(
                    "{}:{}: expected {} tab-separated columns, got {}",
                    path.display(),
                    line_no,
                    COLUMNS.len(),
                    fields.len()
                )));
            }
            rows.push(Row {
                path: fields[0].to_string(),
                change: fields[1].to_string(),
                why: fields[2].to_string(),
                line: line_no,
            });
        }
        match (base, tree) {
            (Some(b), Some(t)) => Ok(Changes {
                path: path.to_path_buf(),
                base: b,
                tree: t,
                rows,
            }),
            _ => Err(ToolError(format!("{}: no `# base` line", path.display()))),
        }
    }

    pub fn errors(&self, local_dir_label: &str) -> Vec<String> {
        let mut errs = Vec::new();
        for (name, value) in [("base", &self.base), ("tree", &self.tree)] {
            if value.len() != 40 || !value.chars().all(|c| c.is_ascii_hexdigit()) {
                errs.push(format!("the base line's {name} is not a full object id"));
            }
        }
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for row in &self.rows {
            let where_ = format!("line {} ({})", row.line, row.path);
            if let Some(&prev) = seen.get(row.path.as_str()) {
                errs.push(format!("{where_}: duplicate of line {prev}"));
            }
            seen.insert(&row.path, row.line);
            if !KINDS.contains(&row.change.as_str()) {
                errs.push(format!(
                    "{where_}: change {:?} is not one of {}",
                    row.change,
                    KINDS.join(", ")
                ));
            } else if row.is_prefix() && row.change == "modified" {
                errs.push(format!(
                    "{where_}: only an `added` or `deleted` row may name a directory"
                ));
            }
            if row.path.is_empty()
                || row.path.starts_with('/')
                || row.path.split('/').any(|s| s == ".." || s == ".")
            {
                errs.push(format!(
                    "{where_}: path is not relative to {local_dir_label}"
                ));
            }
            let why_trimmed = row.why.trim();
            if why_trimmed.is_empty() || why_trimmed == "-" {
                errs.push(format!("{where_}: say why this copy differs"));
            }
        }
        errs
    }

    /// Resolves the most specific row covering `path`.
    /// Exact matches win over prefix rows; among prefix rows, the longest prefix wins.
    pub fn row_for(&self, path: &str) -> Option<&Row> {
        if let Some(exact) = self.rows.iter().find(|r| !r.is_prefix() && r.covers(path)) {
            return Some(exact);
        }
        self.rows
            .iter()
            .filter(|r| r.is_prefix() && r.covers(path))
            .max_by_key(|r| r.path.len())
    }

    pub fn set_base(&mut self, base: &str, tree: &str) -> Result<(), ToolError> {
        let text = fs::read_to_string(&self.path)
            .map_err(|e| ToolError(format!("{}: {}", self.path.display(), e)))?;
        let new_text = text
            .lines()
            .map(|line| {
                if line.starts_with("# base\t") {
                    format!("# base\t{base}\ttree\t{tree}")
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        fs::write(&self.path, new_text)
            .map_err(|e| ToolError(format!("{}: {}", self.path.display(), e)))?;
        self.base = base.to_string();
        self.tree = tree.to_string();
        Ok(())
    }
}

// --- Git helpers & Upstream bare clone ---

fn git(
    args: &[&str],
    git_dir: Option<&Path>,
    cwd: Option<&Path>,
    check: bool,
    input: Option<&[u8]>,
) -> Result<Output, ToolError> {
    let mut cmd = Command::new("git");
    if let Some(d) = git_dir {
        cmd.arg("--git-dir").arg(d);
    }
    cmd.args(args);
    if let Some(c) = cwd {
        cmd.current_dir(c);
    }
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let output = if let Some(inp) = input {
        let mut child = cmd
            .spawn()
            .map_err(|e| ToolError(format!("git spawn: {e}")))?;
        child
            .stdin
            .as_mut()
            .expect("piped stdin")
            .write_all(inp)
            .map_err(|e| ToolError(format!("git stdin: {e}")))?;
        child
            .wait_with_output()
            .map_err(|e| ToolError(format!("git wait: {e}")))?
    } else {
        cmd.output().map_err(|e| ToolError(format!("git: {e}")))?
    };
    if check && output.status.code().unwrap_or(1) != 0 {
        return Err(ToolError(format!(
            "git {} failed ({}): {}",
            args.join(" "),
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output)
}

fn git_out(args: &[&str], git_dir: Option<&Path>, cwd: Option<&Path>) -> Result<String, ToolError> {
    let output = git(args, git_dir, cwd, true, None)?;
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

pub struct Upstream {
    pub url: String,
    pub branch: String,
    pub dir: PathBuf,
    pub ref_: String,
}

impl Upstream {
    pub fn new(url: &str, branch: &str, cache_dir: &Path, fetch: bool) -> Result<Self, ToolError> {
        let dir = cache_dir.join("upstream.git");
        let ref_ = format!("refs/heads/{branch}");
        let ups = Upstream {
            url: url.to_string(),
            branch: branch.to_string(),
            dir: dir.clone(),
            ref_,
        };
        if !fetch {
            if !dir.exists() {
                return Err(ToolError(format!(
                    "no upstream clone at {}; run without --no-fetch once",
                    dir.display()
                )));
            }
            return Ok(ups);
        }
        if !dir.exists() {
            if let Some(parent) = dir.parent() {
                fs::create_dir_all(parent).map_err(|e| ToolError(format!("mkdir: {e}")))?;
            }
            let dir_s = dir.to_string_lossy().to_string();
            git(
                &[
                    "clone",
                    "--quiet",
                    "--bare",
                    "--filter=blob:none",
                    url,
                    &dir_s,
                ],
                None,
                None,
                true,
                None,
            )?;
        }
        git(
            &["remote", "set-url", "origin", url],
            Some(&dir),
            None,
            true,
            None,
        )?;
        let fetch_spec = format!("+{}:{}", ups.ref_, ups.ref_);
        git(
            &["fetch", "--quiet", "--force", "origin", &fetch_spec],
            Some(&dir),
            None,
            true,
            None,
        )?;
        Ok(ups)
    }

    fn run(&self, args: &[&str]) -> Result<String, ToolError> {
        git_out(args, Some(&self.dir), None)
    }

    pub fn head(&self) -> Result<String, ToolError> {
        Ok(self.run(&["rev-parse", &self.ref_])?.trim().to_string())
    }

    pub fn resolve(&self, rev: &str) -> Result<String, ToolError> {
        let spec = format!("{rev}^{{commit}}");
        Ok(self
            .run(&["rev-parse", "--verify", &spec])?
            .trim()
            .to_string())
    }

    pub fn tree_of(&self, commit: &str) -> Result<String, ToolError> {
        let spec = format!("{commit}^{{tree}}");
        Ok(self.run(&["rev-parse", &spec])?.trim().to_string())
    }

    pub fn resolve_base(&self, changes: &Changes) -> Result<(String, bool), ToolError> {
        let out = git(
            &["merge-base", "--is-ancestor", &changes.base, &self.ref_],
            Some(&self.dir),
            None,
            false,
            None,
        )?;
        if out.status.code().unwrap_or(1) == 0 {
            return Ok((changes.base.clone(), false));
        }
        let log = self.run(&["log", "--reverse", "--format=%H %T", &self.ref_])?;
        for line in log.lines() {
            let mut parts = line.splitn(2, ' ');
            if let (Some(commit), Some(tree)) = (parts.next(), parts.next()) {
                if tree == changes.tree {
                    return Ok((commit.to_string(), true));
                }
            }
        }
        Err(ToolError(format!(
            "base {} is not on upstream {} and no commit there has its tree {}; \
             upstream rewrote history past it. Find the matching commit by hand and set the `# base` line.",
            short_sha(&changes.base, 10),
            self.branch,
            short_sha(&changes.tree, 10)
        )))
    }

    pub fn commits_between(
        &self,
        base: &str,
        target: &str,
    ) -> Result<(usize, Vec<(String, String, String)>), ToolError> {
        let rng = format!("{base}..{target}");
        let every: usize = self
            .run(&["rev-list", "--count", &rng])?
            .trim()
            .parse()
            .unwrap_or(0);
        let fmt = "--format=%H%x00%as%x00%s";
        let raw = self.run(&["log", "--reverse", "--first-parent", fmt, &rng])?;
        let mut line = Vec::new();
        for l in raw.lines() {
            if l.starts_with("commit ") {
                continue;
            }
            let parts: Vec<&str> = l.splitn(3, '\0').collect();
            if parts.len() == 3 {
                line.push((
                    parts[0].to_string(),
                    parts[1].to_string(),
                    parts[2].to_string(),
                ));
            }
        }
        Ok((every, line))
    }

    pub fn entries(&self, commit: &str) -> Result<BTreeMap<String, (String, String)>, ToolError> {
        let raw = self.run(&["ls-tree", "-r", "-z", "--full-tree", commit])?;
        let mut result = BTreeMap::new();
        for item in raw.split('\0') {
            if item.is_empty() {
                continue;
            }
            if let Some((meta, path)) = item.split_once('\t') {
                let parts: Vec<&str> = meta.split_whitespace().collect();
                if parts.len() >= 3 && parts[1] == "blob" {
                    result.insert(
                        path.to_string(),
                        (parts[0].to_string(), parts[2].to_string()),
                    );
                }
            }
        }
        Ok(result)
    }

    pub fn changes_between(
        &self,
        base: &str,
        target: &str,
    ) -> Result<Vec<(char, String, (String, String), (String, String))>, ToolError> {
        let raw = self.run(&["diff-tree", "-r", "-z", "--no-renames", base, target])?;
        let parts: Vec<&str> = raw.split('\0').collect();
        let mut result = Vec::new();
        let mut i = 0;
        while i < parts.len().saturating_sub(1) {
            let meta = parts[i];
            if !meta.starts_with(':') {
                i += 1;
                continue;
            }
            let fields: Vec<&str> = meta[1..].split_whitespace().collect();
            if fields.len() < 5 {
                i += 1;
                continue;
            }
            let status = fields[4].chars().next().unwrap_or('?');
            let path = parts[i + 1].to_string();
            result.push((
                status,
                path,
                (fields[0].to_string(), fields[2].to_string()),
                (fields[1].to_string(), fields[3].to_string()),
            ));
            i += 2;
        }
        Ok(result)
    }

    pub fn blob(&self, sha: &str) -> Result<Vec<u8>, ToolError> {
        let output = git(
            &["cat-file", "blob", sha],
            Some(&self.dir),
            None,
            true,
            None,
        )?;
        Ok(output.stdout)
    }
}

// --- Local files ---

#[derive(Debug)]
pub struct Local {
    pub mode: String,
    pub sha: String,
    pub data: Vec<u8>,
}

pub fn local_files(root: &Path, cfg: &Config) -> Result<BTreeMap<String, Local>, ToolError> {
    let dir_rel = cfg.normalized_local_dir();
    let raw = git_out(
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            dir_rel,
        ],
        None,
        Some(root),
    )?;
    let mut result = BTreeMap::new();
    let prefix = if dir_rel.is_empty() {
        String::new()
    } else {
        format!("{dir_rel}/")
    };
    let mut paths: Vec<&str> = raw.split('\0').collect();
    paths.sort_unstable();
    paths.dedup();
    for rel in paths {
        if rel.is_empty() || (!prefix.is_empty() && !rel.starts_with(&prefix)) {
            continue;
        }
        let full = root.join(rel);
        let key = &rel[prefix.len()..];
        if full
            .symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            let target = fs::read_link(&full)
                .map_err(|e| ToolError(format!("readlink {}: {}", full.display(), e)))?;
            let data = target.to_string_lossy().as_bytes().to_vec();
            result.insert(
                key.to_string(),
                Local {
                    mode: "120000".to_string(),
                    sha: blob_id(&data),
                    data,
                },
            );
            continue;
        }
        if !full.is_file() {
            continue;
        }
        let data =
            fs::read(&full).map_err(|e| ToolError(format!("read {}: {}", full.display(), e)))?;
        let meta = full
            .metadata()
            .map_err(|e| ToolError(format!("stat {}: {}", full.display(), e)))?;
        let mode = if meta.permissions().mode() & 0o100 != 0 {
            "100755"
        } else {
            "100644"
        };
        let body = if !cfg.strip_mit_header || is_binary(&data) {
            data.clone()
        } else {
            split_header_owned(&data).body
        };
        result.insert(
            key.to_string(),
            Local {
                mode: mode.to_string(),
                sha: blob_id(&body),
                data,
            },
        );
    }
    Ok(result)
}

// --- Differences & drift ---

pub fn differences(
    local: &BTreeMap<String, Local>,
    base_entries: &BTreeMap<String, (String, String)>,
) -> BTreeMap<String, String> {
    let mut all_paths: BTreeSet<&str> = BTreeSet::new();
    for k in local.keys() {
        all_paths.insert(k);
    }
    for k in base_entries.keys() {
        all_paths.insert(k);
    }
    let mut result = BTreeMap::new();
    for path in all_paths {
        let mine = local.get(path);
        let theirs = base_entries.get(path);
        match (mine, theirs) {
            (None, Some(_)) => {
                result.insert(path.to_string(), "deleted".to_string());
            }
            (Some(_), None) => {
                result.insert(path.to_string(), "added".to_string());
            }
            (Some(m), Some(t)) => {
                if (m.mode.as_str(), m.sha.as_str()) != (t.0.as_str(), t.1.as_str()) {
                    result.insert(path.to_string(), "modified".to_string());
                }
            }
            (None, None) => {}
        }
    }
    result
}

pub fn check_drift(
    changes: &Changes,
    local: &BTreeMap<String, Local>,
    base_entries: &BTreeMap<String, (String, String)>,
) -> Vec<String> {
    let found = differences(local, base_entries);
    let mut problems = Vec::new();
    let mut active_lines: BTreeSet<usize> = BTreeSet::new();
    for (path, kind) in &found {
        match changes.row_for(path) {
            None => {
                problems.push(format!(
                    "{path}: {kind} here, but local-changes.tsv does not list it. \
                     List it with why, or make it match upstream."
                ));
            }
            Some(r) => {
                active_lines.insert(r.line);
                if r.change != *kind {
                    problems.push(format!(
                        "{path}: listed as {} on line {}, but is {kind}",
                        r.change, r.line
                    ));
                }
            }
        }
    }
    for row in &changes.rows {
        if !active_lines.contains(&row.line) {
            problems.push(format!(
                "line {} ({}): listed as {}, but matches upstream (or is shadowed); remove the row",
                row.line, row.path, row.change
            ));
        }
    }
    problems
}

// --- Sync ---

#[derive(Debug, Default)]
pub struct SyncReport {
    pub base: String,
    pub target: String,
    pub taken: Vec<String>,
    pub merged: Vec<(String, String)>,
    pub added: Vec<String>,
    pub deleted: Vec<String>,
    pub dropped: Vec<(String, String)>,
    pub conflicts: Vec<(String, String)>,
    pub new_top_level: Vec<String>,
    pub ignored: Vec<String>,
    pub triggered_hints: Vec<(String, Vec<String>)>,
    pub commits: usize,
    pub line: Vec<(String, String, String)>,
}

pub fn merge3(
    ours: &[u8],
    base: &[u8],
    theirs: &[u8],
    labels: &[&str; 3],
) -> Result<(Vec<u8>, i32), ToolError> {
    let tmp = tempdir::tempdir().map_err(|e| ToolError(format!("tempdir: {e}")))?;
    let write_tmp = |name: &str, data: &[u8]| -> Result<PathBuf, ToolError> {
        let p = tmp.path().join(name);
        fs::write(&p, data).map_err(|e| ToolError(format!("write {name}: {e}")))?;
        Ok(p)
    };
    let ours_p = write_tmp("ours", ours)?;
    let base_p = write_tmp("base", base)?;
    let theirs_p = write_tmp("theirs", theirs)?;
    let output = git(
        &[
            "merge-file",
            "-p",
            "-L",
            labels[0],
            "-L",
            labels[1],
            "-L",
            labels[2],
            ours_p.to_str().unwrap(),
            base_p.to_str().unwrap(),
            theirs_p.to_str().unwrap(),
        ],
        None,
        None,
        false,
        None,
    )?;
    let code = output.status.code().unwrap_or(-1);
    if !(0..=127).contains(&code) {
        return Err(ToolError(format!(
            "git merge-file failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok((output.stdout, code))
}

mod tempdir {
    use std::fs;
    use std::path::{Path, PathBuf};

    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn tempdir() -> Result<TempDir, std::io::Error> {
        let base = std::env::temp_dir();
        let mut rng_seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        rng_seed ^= std::process::id() as u64;
        for _ in 0..100 {
            rng_seed = rng_seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let dir = base.join(format!("vitruvian_upstream_track_{rng_seed:016x}"));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(TempDir(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("could not create temp dir"))
    }
}

fn write_file(path: &Path, data: &[u8], mode: &str) -> Result<(), ToolError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| ToolError(format!("mkdir {}: {}", parent.display(), e)))?;
    }
    let is_symlink = path
        .symlink_metadata()
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    if is_symlink || mode == "120000" {
        if path.exists() || is_symlink {
            fs::remove_file(path)
                .map_err(|e| ToolError(format!("unlink {}: {}", path.display(), e)))?;
        }
        if mode == "120000" {
            let target = String::from_utf8_lossy(data);
            std::os::unix::fs::symlink(target.as_ref(), path)
                .map_err(|e| ToolError(format!("symlink {}: {}", path.display(), e)))?;
            return Ok(());
        }
    }
    fs::write(path, data).map_err(|e| ToolError(format!("write {}: {}", path.display(), e)))?;
    let meta = path
        .metadata()
        .map_err(|e| ToolError(format!("stat {}: {}", path.display(), e)))?;
    let current = meta.permissions().mode();
    let new_mode = if mode == "100755" {
        current | 0o111
    } else {
        current & !0o111
    };
    fs::set_permissions(path, fs::Permissions::from_mode(new_mode))
        .map_err(|e| ToolError(format!("chmod {}: {}", path.display(), e)))?;
    Ok(())
}

fn prune_empty_parents(mut dir: Option<&Path>, stop_at: &Path) {
    while let Some(d) = dir {
        if d == stop_at || !d.starts_with(stop_at) {
            break;
        }
        match fs::remove_dir(d) {
            Ok(()) => dir = d.parent(),
            Err(_) => break,
        }
    }
}

pub fn sync(
    root: &Path,
    cfg: &Config,
    changes: &mut Changes,
    upstream: &Upstream,
    target: &str,
    dry_run: bool,
) -> Result<SyncReport, ToolError> {
    let (base, _) = upstream.resolve_base(changes)?;
    let target = upstream.resolve(target)?;
    let mut report = SyncReport {
        base: base.clone(),
        target: target.clone(),
        ..Default::default()
    };
    let (commits, line) = upstream.commits_between(&base, &target)?;
    report.commits = commits;
    report.line = line;
    if base == target {
        return Ok(report);
    }
    let local = local_files(root, cfg)?;
    let labels = [
        "this copy".to_string(),
        format!("upstream {}", short_sha(&base, 10)),
        format!("upstream {}", short_sha(&target, 10)),
    ];
    let dir_rel = cfg.normalized_local_dir();
    let dest_root = root.join(dir_rel);
    let mut written = Vec::new();
    let mut hint_hits: Vec<Vec<String>> = vec![Vec::new(); cfg.watch_hints.len()];

    for (status, path, old, new) in upstream.changes_between(&base, &target)? {
        for (idx, hint) in cfg.watch_hints.iter().enumerate() {
            if hint.matches(&path) {
                hint_hits[idx].push(path.clone());
            }
        }
        let row = changes.row_for(&path);
        let why = row.map(|r| r.why.clone()).unwrap_or_default();
        let mine = local.get(&path);
        let dest = dest_root.join(&path);

        if status == 'A' {
            if mine.is_none() {
                if row.map(|r| r.change.as_str()) == Some("deleted") {
                    report.dropped.push((path, why));
                } else {
                    if !dry_run {
                        let data = upstream.blob(&new.1)?;
                        write_file(&dest, &data, &new.0)?;
                        written.push(path.clone());
                    }
                    report.added.push(path);
                }
            } else {
                let m = mine.unwrap();
                if (m.mode.as_str(), m.sha.as_str()) != (new.0.as_str(), new.1.as_str()) {
                    report.conflicts.push((
                        path,
                        format!(
                            "upstream added it, and this copy has its own ({}): keep one",
                            if why.is_empty() { "unlisted" } else { &why }
                        ),
                    ));
                }
            }
            continue;
        }
        if status == 'D' {
            if mine.is_none() {
                continue;
            }
            let m = mine.unwrap();
            if (m.mode.as_str(), m.sha.as_str()) == (old.0.as_str(), old.1.as_str()) {
                if !dry_run {
                    let _ = fs::remove_file(&dest);
                    prune_empty_parents(dest.parent(), &dest_root);
                }
                report.deleted.push(path);
            } else {
                report.conflicts.push((
                    path,
                    format!(
                        "upstream deleted it, and this copy changes it ({}): \
                         drop the change or keep the file as `added`",
                        if why.is_empty() { "unlisted" } else { &why }
                    ),
                ));
            }
            continue;
        }
        // Modified (or type-changed)
        if mine.is_none() {
            if row.map(|r| r.change.as_str()) == Some("deleted") {
                report.dropped.push((path, why));
            } else {
                report.conflicts.push((
                    path,
                    "upstream changed it, and it is missing here".to_string(),
                ));
            }
            continue;
        }
        let m = mine.unwrap();
        let mode = if m.mode == old.0 {
            new.0.clone()
        } else {
            m.mode.clone()
        };
        if m.sha == old.1 {
            if !dry_run {
                let data = upstream.blob(&new.1)?;
                let out = if !cfg.strip_mit_header || is_binary(&data) {
                    data
                } else {
                    let sr = split_header_owned(&m.data);
                    join_header(&data, &sr.header, sr.line)
                };
                write_file(&dest, &out, &mode)?;
                written.push(path.clone());
            }
            report.taken.push(path);
            continue;
        }
        let theirs = upstream.blob(&new.1)?;
        let older = upstream.blob(&old.1)?;
        if is_binary(&m.data) || is_binary(&theirs) || is_binary(&older) {
            report.conflicts.push((
                path,
                "binary, changed both here and upstream: pick one by hand".to_string(),
            ));
            continue;
        }
        let (ours_body, header, header_line) = if cfg.strip_mit_header {
            let sr = split_header_owned(&m.data);
            (sr.body, sr.header, sr.line)
        } else {
            (m.data.clone(), Vec::new(), 0)
        };
        let (merged, conflicts) = merge3(
            &ours_body,
            &older,
            &theirs,
            &[labels[0].as_str(), labels[1].as_str(), labels[2].as_str()],
        )?;
        if !dry_run {
            let out = if cfg.strip_mit_header {
                join_header(&merged, &header, header_line)
            } else {
                merged
            };
            write_file(&dest, &out, &mode)?;
            written.push(path.clone());
        }
        if conflicts > 0 {
            report
                .conflicts
                .push((path, format!("{conflicts} conflict(s) marked in the file")));
        } else {
            report.merged.push((
                path,
                if why.is_empty() {
                    "unlisted".to_string()
                } else {
                    why
                },
            ));
        }
    }

    for (hint, paths) in cfg.watch_hints.iter().zip(hint_hits.into_iter()) {
        if !paths.is_empty() {
            report.triggered_hints.push((hint.message.clone(), paths));
        }
    }

    let base_entries = upstream.entries(&base)?;
    let target_entries = upstream.entries(&target)?;
    let old_top: BTreeSet<String> = base_entries
        .keys()
        .filter_map(|p| p.split('/').next().map(String::from))
        .collect();
    report.new_top_level = target_entries
        .keys()
        .filter_map(|p| p.split('/').next().map(String::from))
        .collect::<BTreeSet<_>>()
        .difference(&old_top)
        .filter(|top| {
            let probe = format!("{top}/");
            changes.row_for(&probe).map(|r| r.change.as_str()) != Some("deleted")
                && changes.row_for(top).map(|r| r.change.as_str()) != Some("deleted")
        })
        .cloned()
        .collect();

    if !written.is_empty() {
        let input_bytes: Vec<u8> = written
            .iter()
            .flat_map(|p| {
                let rel = if dir_rel.is_empty() {
                    p.clone()
                } else {
                    format!("{dir_rel}/{p}")
                };
                let mut v = rel.into_bytes();
                v.push(0);
                v
            })
            .collect();
        let proc = git(
            &["check-ignore", "--stdin", "-z"],
            None,
            Some(root),
            false,
            Some(&input_bytes),
        )?;
        report.ignored = String::from_utf8_lossy(&proc.stdout)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
    }
    if !dry_run {
        changes.set_base(&target, &upstream.tree_of(&target)?)?;
    }
    Ok(report)
}

fn commit_link(upstream_url: &str, sha: &str) -> String {
    let url = upstream_url.trim_end_matches('/');
    format!("[`{}`]({url}/commit/{sha})", short_sha(sha, 10))
}

pub fn report_markdown(cfg: &Config, r: &SyncReport, dry_run: bool) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "## Upstream {} → {}{}",
        commit_link(&cfg.upstream_url, &r.base),
        commit_link(&cfg.upstream_url, &r.target),
        if dry_run { " (dry run)" } else { "" }
    ));
    lines.push(String::new());
    lines.push(format!(
        "{} upstream commit(s); {} on the first-parent line, listed below. \
         {} file(s) took upstream's version, {} added, \
         {} deleted, {} merged into a local change, \
         {} excluded, {} conflict(s).",
        r.commits,
        r.line.len(),
        r.taken.len(),
        r.added.len(),
        r.deleted.len(),
        r.merged.len(),
        r.dropped.len(),
        r.conflicts.len()
    ));
    lines.push(String::new());

    let mut section = |title: &str, items: &[String]| {
        if !items.is_empty() {
            lines.push(format!("### {title}"));
            lines.push(String::new());
            for item in items {
                lines.push(format!("- {item}"));
            }
            lines.push(String::new());
        }
    };
    section(
        "Conflicts: resolve each before committing",
        &r.conflicts
            .iter()
            .map(|(p, w)| format!("`{p}`: {w}"))
            .collect::<Vec<_>>(),
    );
    section(
        "Merged into a file this copy changes: check the change still does its job",
        &r.merged
            .iter()
            .map(|(p, w)| format!("`{p}`: {w}"))
            .collect::<Vec<_>>(),
    );
    section(
        "Upstream added or changed a file this copy excludes",
        &r.dropped
            .iter()
            .map(|(p, w)| format!("`{p}`: {w}"))
            .collect::<Vec<_>>(),
    );

    let mut follow = Vec::new();
    if cfg.strip_mit_header && !r.added.is_empty() {
        follow.push(format!(
            "{} new file(s): run `bazel run //tools/license:add` to give them the MIT header",
            r.added.len()
        ));
    }
    if !r.new_top_level.is_empty() {
        follow.push(format!(
            "new top-level upstream entries {}: decide whether to vendor or exclude them in `local-changes.tsv`",
            r.new_top_level
                .iter()
                .map(|p| format!("`{p}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for (msg, paths) in &r.triggered_hints {
        let preview_limit = 10;
        let shown: Vec<String> = paths
            .iter()
            .take(preview_limit)
            .map(|p| format!("`{p}`"))
            .collect();
        let suffix = if paths.len() > preview_limit {
            format!(", … (+{} more)", paths.len() - preview_limit)
        } else {
            String::new()
        };
        follow.push(format!(
            "{msg} ({} file(s): {}{suffix})",
            paths.len(),
            shown.join(", ")
        ));
    }
    if !r.ignored.is_empty() {
        follow.push(format!(
            "written but ignored by git here, so not committed unless forced: {}",
            r.ignored
                .iter()
                .map(|p| format!("`{p}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    section("Follow-ups", &follow);

    if !r.line.is_empty() {
        lines.push("### What landed upstream".to_string());
        lines.push(String::new());
        for (sha, date, subject) in &r.line {
            lines.push(format!(
                "- {} {date} {subject}",
                commit_link(&cfg.upstream_url, sha)
            ));
        }
        lines.push(String::new());
    }
    lines.join("\n")
}

// --- Status ---

pub struct Status {
    pub head: String,
    pub base: String,
    pub reanchored: bool,
    pub commits: usize,
    pub line: Vec<(String, String, String)>,
    pub drift: Vec<String>,
}

pub fn status_markdown(cfg: &Config, s: &Status, previous_body: Option<&str>) -> String {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    if let Some(body) = previous_body {
        if let Some(start) = body.find("<!-- behind-shas: ") {
            let rest = &body[start + 18..];
            if let Some(end) = rest.find(" -->") {
                for sha in rest[..end].split_whitespace() {
                    seen.insert(sha.to_string());
                }
            }
        }
    }
    let new_count = s
        .line
        .iter()
        .filter(|c| !seen.contains(short_sha(&c.0, 12)))
        .count();

    let mut lines = Vec::new();
    lines.push(format!(
        "<!-- upstream-watch behind: {} drift: {} new: {} -->",
        s.commits,
        s.drift.len(),
        new_count
    ));
    lines.push(format!(
        "<!-- behind-shas: {} -->",
        s.line
            .iter()
            .map(|c| short_sha(&c.0, 12).to_string())
            .collect::<Vec<_>>()
            .join(" ")
    ));
    lines.push(format!(
        "Upstream [{}]({}) `{}` is at {}. \
         `{}` matches {}, **{}** commit(s) behind.",
        cfg.upstream_name,
        cfg.upstream_url,
        cfg.upstream_branch,
        commit_link(&cfg.upstream_url, &s.head),
        cfg.normalized_local_dir(),
        commit_link(&cfg.upstream_url, &s.base),
        s.commits
    ));
    lines.push(String::new());
    lines.push(format!(
        "Sync: follow `{}`; the merge itself is `bazel run {} -- sync`.",
        cfg.sync_doc, cfg.bazel_target
    ));
    lines.push(String::new());
    if s.reanchored {
        lines.push(format!(
            "Upstream rewrote its history: the base is now {} (same tree).",
            commit_link(&cfg.upstream_url, &s.base)
        ));
        lines.push(String::new());
    }
    if !s.drift.is_empty() {
        lines.push(
            "### This copy differs from upstream in ways `local-changes.tsv` does not say"
                .to_string(),
        );
        lines.push(String::new());
        for p in &s.drift {
            lines.push(format!("- {p}"));
        }
        lines.push(String::new());
    }
    if !s.line.is_empty() {
        lines.push(format!(
            "### Landed upstream since the base ({})",
            s.line.len()
        ));
        lines.push(String::new());
        let limit = std::cmp::min(s.line.len(), 200);
        for (sha, date, subject) in &s.line[..limit] {
            lines.push(format!(
                "- {} {date} {subject}",
                commit_link(&cfg.upstream_url, sha)
            ));
        }
        if s.line.len() > 200 {
            lines.push(format!("- … and {} more", s.line.len() - 200));
        }
    }
    lines.join("\n")
}

// --- CLI helpers & commands ---

pub fn repo_root(arg: Option<&str>) -> Result<PathBuf, ToolError> {
    if let Some(a) = arg {
        return Ok(PathBuf::from(a));
    }
    if let Ok(env) = std::env::var("BUILD_WORKSPACE_DIRECTORY") {
        if !env.is_empty() {
            return Ok(PathBuf::from(env));
        }
    }
    let out = git_out(&["rev-parse", "--show-toplevel"], None, None)?;
    Ok(PathBuf::from(out.trim()))
}

pub fn cache_dir(arg: Option<&str>, cache_slug: &str) -> PathBuf {
    if let Some(a) = arg {
        return PathBuf::from(a);
    }
    let base = std::env::var("XDG_CACHE_HOME").unwrap_or_else(|_| {
        let home = std::env::var("HOME").unwrap_or_else(|_| "~".to_string());
        format!("{home}/.cache")
    });
    PathBuf::from(base).join(format!("vitruvian-upstream-{cache_slug}"))
}

pub fn changes_path(arg: Option<&str>, root: &Path, cfg: &Config) -> PathBuf {
    match arg {
        Some(a) => PathBuf::from(a),
        None => root.join(&cfg.changes_file),
    }
}

pub fn cmd_check_changes(path: &Path, local_dir_label: &str) -> Result<i32, ToolError> {
    let changes = Changes::load(path)?;
    let errs = changes.errors(local_dir_label);
    for e in &errs {
        eprintln!("{}: {e}", path.display());
    }
    if !errs.is_empty() {
        return Ok(1);
    }
    println!(
        "local-changes ok: base {}, {} row(s)",
        short_sha(&changes.base, 10),
        changes.rows.len()
    );
    Ok(0)
}

pub fn get_status(
    root: &Path,
    cfg: &Config,
    changes_path: &Path,
    cache: &Path,
    no_fetch: bool,
) -> Result<Status, ToolError> {
    let changes = Changes::load(changes_path)?;
    let errs = changes.errors(cfg.normalized_local_dir());
    if !errs.is_empty() {
        return Err(ToolError(
            errs.iter()
                .map(|e| format!("{}: {e}", changes_path.display()))
                .collect::<Vec<_>>()
                .join("; "),
        ));
    }
    let upstream = Upstream::new(&cfg.upstream_url, &cfg.upstream_branch, cache, !no_fetch)?;
    let (base, reanchored) = upstream.resolve_base(&changes)?;
    let head = upstream.head()?;
    let (commits, line) = upstream.commits_between(&base, &head)?;
    let local = local_files(root, cfg)?;
    let base_entries = upstream.entries(&base)?;
    let drift = check_drift(&changes, &local, &base_entries);
    Ok(Status {
        head,
        base,
        reanchored,
        commits,
        line,
        drift,
    })
}

pub fn cmd_check(
    root: &Path,
    cfg: &Config,
    changes_path: &Path,
    cache: &Path,
    no_fetch: bool,
) -> Result<i32, ToolError> {
    let s = get_status(root, cfg, changes_path, cache, no_fetch)?;
    for p in &s.drift {
        eprintln!("{p}");
    }
    if !s.drift.is_empty() {
        eprintln!("{} problem(s); see {}", s.drift.len(), cfg.sync_doc);
        return Ok(1);
    }
    println!(
        "ok: {} is upstream {} plus the changes {} lists",
        cfg.normalized_local_dir(),
        short_sha(&s.base, 10),
        cfg.changes_file
    );
    Ok(0)
}

#[allow(clippy::too_many_arguments)]
pub fn cmd_status(
    root: &Path,
    cfg: &Config,
    changes_path: &Path,
    cache: &Path,
    no_fetch: bool,
    check: bool,
    markdown: bool,
    previous_body: Option<&str>,
) -> Result<i32, ToolError> {
    let s = get_status(root, cfg, changes_path, cache, no_fetch)?;
    if markdown {
        let body = match previous_body {
            Some(p) => {
                let text = fs::read_to_string(p).map_err(|e| ToolError(format!("{p}: {e}")))?;
                Some(text)
            }
            None => None,
        };
        println!("{}", status_markdown(cfg, &s, body.as_deref()));
    } else {
        print!(
            "upstream {} ({}) at {}; base {}",
            cfg.upstream_name,
            cfg.upstream_branch,
            short_sha(&s.head, 10),
            short_sha(&s.base, 10)
        );
        if s.reanchored {
            print!(" (re-anchored by tree after an upstream history rewrite)");
        }
        println!();
        println!(
            "{} commit(s) behind, {} on the first-parent line",
            s.commits,
            s.line.len()
        );
        for (sha, date, subject) in &s.line {
            println!("  {} {date} {subject}", short_sha(sha, 10));
        }
        if !s.drift.is_empty() {
            println!("{} problem(s) with local-changes.tsv:", s.drift.len());
            for p in &s.drift {
                println!("  {p}");
            }
        }
    }
    if check && (s.commits > 0 || !s.drift.is_empty()) {
        return Ok(1);
    }
    Ok(0)
}

#[allow(clippy::too_many_arguments)]
pub fn cmd_sync(
    root: &Path,
    cfg: &Config,
    changes_path: &Path,
    cache: &Path,
    no_fetch: bool,
    to: Option<&str>,
    dry_run: bool,
    report_path: Option<&str>,
    allow_dirty: bool,
) -> Result<i32, ToolError> {
    let mut changes = Changes::load(changes_path)?;
    let errs = changes.errors(cfg.normalized_local_dir());
    if !errs.is_empty() {
        return Err(ToolError(
            errs.iter()
                .map(|e| format!("{}: {e}", changes_path.display()))
                .collect::<Vec<_>>()
                .join("; "),
        ));
    }
    if !allow_dirty && !dry_run {
        let dir_rel = cfg.normalized_local_dir();
        let dirty = git_out(
            &["status", "--porcelain", "--", dir_rel, &cfg.changes_file],
            None,
            Some(root),
        )?;
        if !dirty.trim().is_empty() {
            return Err(ToolError(format!(
                "{dir_rel} (or {}) has uncommitted changes; commit them first, or pass --allow-dirty",
                cfg.changes_file
            )));
        }
    }
    let upstream = Upstream::new(&cfg.upstream_url, &cfg.upstream_branch, cache, !no_fetch)?;
    let target = to.unwrap_or(&upstream.ref_);
    let report = sync(root, cfg, &mut changes, &upstream, target, dry_run)?;
    let text = report_markdown(cfg, &report, dry_run);
    if let Some(rp) = report_path {
        fs::write(rp, format!("{text}\n")).map_err(|e| ToolError(format!("{rp}: {e}")))?;
    }
    println!("{text}");
    if !report.conflicts.is_empty() {
        Ok(1)
    } else {
        Ok(0)
    }
}

pub fn cmd_print_base(
    cfg: &Config,
    cache: &Path,
    no_fetch: bool,
    rev: Option<&str>,
) -> Result<i32, ToolError> {
    let upstream = Upstream::new(&cfg.upstream_url, &cfg.upstream_branch, cache, !no_fetch)?;
    let target = rev.unwrap_or(&upstream.ref_);
    let commit = upstream.resolve(target)?;
    let tree = upstream.tree_of(&commit)?;
    println!("# base\t{commit}\ttree\t{tree}");
    Ok(0)
}

fn usage() -> i32 {
    eprintln!(
        "Usage: track_upstream [--from-build //PKG:TARGET] [--root DIR] [--changes PATH] [--local-dir DIR] \
         [--upstream-url URL] [--upstream-branch BRANCH] [--cache DIR] [--no-fetch] <command> [options]\n\
         \n\
         --from-build reads the settings from PKG's upstream_tracking(...) call (outside Bazel);\n\
         it must come first. Without it the settings are the ones Bazel compiled in.\n\
         \n\
         Commands:\n\
         \x20 check-changes       validate local-changes.tsv (offline)\n\
         \x20 check               exit 1 unless the local copy is the base plus the listed changes\n\
         \x20 status [--check] [--markdown] [--previous-body FILE]\n\
         \x20 sync [--to REV] [--dry-run] [--report FILE] [--allow-dirty]\n\
         \x20 print-base [REV]    print the `# base<TAB>sha<TAB>tree<TAB>tree` line for REV (default: upstream head)"
    );
    2
}

pub fn run_cli(mut cfg: Config, args: &[&str]) -> i32 {
    let mut root_arg = None;
    let mut changes_arg = None;
    let mut cache_arg = None;
    let mut no_fetch = false;
    let mut i = 0;

    while i < args.len() {
        match args[i] {
            "--root" => {
                if i + 1 >= args.len() {
                    return usage();
                }
                root_arg = Some(args[i + 1]);
                i += 2;
            }
            "--changes" => {
                if i + 1 >= args.len() {
                    return usage();
                }
                changes_arg = Some(args[i + 1]);
                i += 2;
            }
            "--local-dir" => {
                if i + 1 >= args.len() {
                    return usage();
                }
                cfg.local_dir = args[i + 1].to_string();
                i += 2;
            }
            "--upstream-url" => {
                if i + 1 >= args.len() {
                    return usage();
                }
                cfg.upstream_url = args[i + 1].to_string();
                i += 2;
            }
            "--upstream-branch" => {
                if i + 1 >= args.len() {
                    return usage();
                }
                cfg.upstream_branch = args[i + 1].to_string();
                i += 2;
            }
            "--cache" => {
                if i + 1 >= args.len() {
                    return usage();
                }
                cache_arg = Some(args[i + 1]);
                i += 2;
            }
            "--no-fetch" => {
                no_fetch = true;
                i += 1;
            }
            "--help" | "-h" => {
                usage();
                return 0;
            }
            _ => break,
        }
    }

    if i >= args.len() {
        return usage();
    }

    let cmd = args[i];
    let rest = &args[i + 1..];
    let cache = cache_dir(cache_arg, &cfg.cache_slug);

    if cmd == "print-base" {
        let rev = rest.first().copied();
        return match cmd_print_base(&cfg, &cache, no_fetch, rev) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("upstream: {e}");
                2
            }
        };
    }

    let root = match repo_root(root_arg) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("upstream: {e}");
            return 2;
        }
    };
    let cp = changes_path(changes_arg, &root, &cfg);

    match cmd {
        "check-changes" => match cmd_check_changes(&cp, cfg.normalized_local_dir()) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("upstream: {e}");
                2
            }
        },
        "check" => match cmd_check(&root, &cfg, &cp, &cache, no_fetch) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("upstream: {e}");
                2
            }
        },
        "status" => {
            let mut check = false;
            let mut markdown = false;
            let mut previous_body = None;
            let mut j = 0;
            while j < rest.len() {
                match rest[j] {
                    "--check" => {
                        check = true;
                        j += 1;
                    }
                    "--markdown" => {
                        markdown = true;
                        j += 1;
                    }
                    "--previous-body" => {
                        if j + 1 >= rest.len() {
                            return usage();
                        }
                        previous_body = Some(rest[j + 1]);
                        j += 2;
                    }
                    _ => return usage(),
                }
            }
            match cmd_status(
                &root,
                &cfg,
                &cp,
                &cache,
                no_fetch,
                check,
                markdown,
                previous_body,
            ) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("upstream: {e}");
                    2
                }
            }
        }
        "sync" => {
            let mut to = None;
            let mut dry_run = false;
            let mut report_path = None;
            let mut allow_dirty = false;
            let mut j = 0;
            while j < rest.len() {
                match rest[j] {
                    "--to" => {
                        if j + 1 >= rest.len() {
                            return usage();
                        }
                        to = Some(rest[j + 1]);
                        j += 2;
                    }
                    "--dry-run" => {
                        dry_run = true;
                        j += 1;
                    }
                    "--report" => {
                        if j + 1 >= rest.len() {
                            return usage();
                        }
                        report_path = Some(rest[j + 1]);
                        j += 2;
                    }
                    "--allow-dirty" => {
                        allow_dirty = true;
                        j += 1;
                    }
                    _ => return usage(),
                }
            }
            match cmd_sync(
                &root,
                &cfg,
                &cp,
                &cache,
                no_fetch,
                to,
                dry_run,
                report_path,
                allow_dirty,
            ) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("upstream: {e}");
                    2
                }
            }
        }
        _ => {
            eprintln!("unknown command: {cmd}");
            usage()
        }
    }
}

/// Offline validation entrypoint executed by each consumer's `:upstream_test` target.
pub fn run_offline_test(
    changes_file: &Path,
    local_dir_label: &str,
    required_paths: &[&str],
) -> Result<(), ToolError> {
    let changes = Changes::load(changes_file)?;
    let mut errs = changes.errors(local_dir_label);
    for req in required_paths {
        let trimmed = req.trim();
        if trimmed.is_empty() {
            continue;
        }
        if changes.row_for(trimmed).is_none() {
            errs.push(format!(
                "required path `{trimmed}` is not covered by any row in {}",
                changes_file.display()
            ));
        }
    }
    if !errs.is_empty() {
        return Err(ToolError(errs.join("\n")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIT: &str = "Copyright (c) 2026 VitruvianSoftware\n\
\n\
Permission is hereby granted, free of charge, to any person obtaining a copy\n\
of this software ...\n\
\n\
THE SOFTWARE IS PROVIDED \"AS IS\", ... DEALINGS IN THE\n\
SOFTWARE.\n";

    fn js_header() -> String {
        let mut s = String::from("/**\n");
        for line in MIT.lines() {
            let trimmed = format!(" * {line}");
            s.push_str(trimmed.trim_end());
            s.push('\n');
        }
        s.push_str(" */\n\n");
        s
    }

    fn hash_header() -> String {
        let mut s = String::new();
        for line in MIT.lines() {
            let trimmed = format!("# {line}");
            s.push_str(trimmed.trim_end());
            s.push('\n');
        }
        s.push('\n');
        s
    }

    fn html_header() -> String {
        let mut s = String::from("<!--\n");
        for line in MIT.lines() {
            let trimmed = format!(" {line}");
            s.push_str(trimmed.trim_end());
            s.push('\n');
        }
        s.push_str("-->\n\n");
        s
    }

    fn body() -> String {
        (0..12)
            .map(|n| format!("export const line{n} = {n};\n"))
            .collect()
    }

    fn run_git(cwd: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .output()
            .expect("git failed");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn write_file_str(root: &Path, rel: &str, text: &str, executable: bool) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        if executable {
            let mut perms = fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&path, perms).unwrap();
        }
    }

    fn do_commit(root: &Path, message: &str) -> String {
        run_git(root, &["add", "-A"]);
        run_git(root, &["commit", "-q", "-m", message]);
        run_git(root, &["rev-parse", "HEAD"])
    }

    fn init_repo(root: &Path) {
        fs::create_dir_all(root).unwrap();
        run_git(root, &["init", "-q", "-b", "main"]);
        run_git(root, &["config", "user.email", "t@example.com"]);
        run_git(root, &["config", "user.name", "t"]);
    }

    struct ExtensionFixture {
        up: PathBuf,
        mono: PathBuf,
        cache: PathBuf,
        cfg: Config,
        base: String,
    }

    impl ExtensionFixture {
        fn new(tmp: &Path) -> Self {
            let up = tmp.join("upstream");
            let mono = tmp.join("mono");
            let cache = tmp.join("cache");

            init_repo(&up);
            write_file_str(&up, "LICENSE", "MIT Upstream\n", false);
            write_file_str(&up, "server/app.py", "def run():\n    return 'ok'\n", false);
            write_file_str(
                &up,
                "server/paths.py",
                &(0..12)
                    .map(|i| format!("LINE_{i} = {i}\n"))
                    .chain(std::iter::once("ROOT = '/default'\n".to_string()))
                    .chain((0..12).map(|i| format!("TAIL_{i} = {i}\n")))
                    .collect::<String>(),
                false,
            );
            write_file_str(&up, "server/old.py", "old = True\n", false);
            write_file_str(&up, "promo/video.bin", "\0VIDEO\n", false);
            write_file_str(&up, "web/src/App.tsx", "export const App = 1;\n", false);
            write_file_str(
                &up,
                "pyproject.toml",
                "[project]\nversion = \"1.0.0\"\n",
                false,
            );
            let base = do_commit(&up, "initial upstream");
            let base_tree = run_git(&up, &["rev-parse", "HEAD^{tree}"]);

            init_repo(&mono);
            let ext = mono.join("apps/extensions/atrium/vitruvian-demo");
            let vendored = ext.join("upstream");
            write_file_str(&vendored, "LICENSE", "MIT Upstream\n", false);
            write_file_str(
                &vendored,
                "server/app.py",
                "def run():\n    return 'ok'\n",
                false,
            );
            write_file_str(
                &vendored,
                "server/paths.py",
                &(0..12)
                    .map(|i| format!("LINE_{i} = {i}\n"))
                    .chain(std::iter::once("ROOT = '/bundle'\n".to_string()))
                    .chain((0..12).map(|i| format!("TAIL_{i} = {i}\n")))
                    .collect::<String>(),
                false,
            );
            write_file_str(&vendored, "server/old.py", "old = True\n", false);
            write_file_str(&vendored, "server/macos.py", "DARWIN = True\n", false);
            write_file_str(
                &vendored,
                "web/dist/index.html",
                "<html>built</html>\n",
                false,
            );
            write_file_str(
                &ext,
                "local-changes.tsv",
                &format!(
                    "# demo extension changes\n\
                     # base\t{base}\ttree\t{base_tree}\n\
                     # path\tchange\twhy\n\
                     promo/\tdeleted\texcluded promotional media\n\
                     web/\tdeleted\tfrontend source excluded; rebuilt into web/dist/\n\
                     web/dist/\tadded\tprebuilt production frontend bundle\n\
                     pyproject.toml\tdeleted\tdeps locked in python/requirements.lock\n\
                     server/paths.py\tmodified\tpatches/001-paths.patch: honors DEMO_BUNDLE\n\
                     server/macos.py\tadded\tpatches/002-macos.patch: native macOS adapter\n"
                ),
                false,
            );
            do_commit(&mono, "import demo extension");

            let cfg = Config {
                upstream_name: "DemoUpstream".to_string(),
                upstream_url: up.to_string_lossy().to_string(),
                upstream_branch: "main".to_string(),
                local_dir: "apps/extensions/atrium/vitruvian-demo/upstream".to_string(),
                changes_file: "apps/extensions/atrium/vitruvian-demo/local-changes.tsv".to_string(),
                sync_doc: "apps/extensions/atrium/vitruvian-demo/SYNC.md".to_string(),
                bazel_target: "//apps/extensions/atrium/vitruvian-demo:track_upstream".to_string(),
                cache_slug: "vitruvian-demo".to_string(),
                strip_mit_header: false,
                watch_hints: vec![
                    WatchHint {
                        prefix: "web/".to_string(),
                        exclude_prefixes: Vec::new(),
                        message: "Rebuild upstream/web/dist/".to_string(),
                    },
                    WatchHint {
                        prefix: "pyproject.toml".to_string(),
                        exclude_prefixes: Vec::new(),
                        message: "Refresh python locks".to_string(),
                    },
                ],
            };

            ExtensionFixture {
                up,
                mono,
                cache,
                cfg,
                base,
            }
        }

        fn run(&self, args: &[&str], fetch: bool) -> i32 {
            let root_s = self.mono.to_string_lossy().to_string();
            let cache_s = self.cache.to_string_lossy().to_string();
            let mut argv: Vec<&str> = vec!["--root", &root_s, "--cache", &cache_s];
            if !fetch {
                argv.push("--no-fetch");
            }
            argv.extend_from_slice(args);
            run_cli(self.cfg.clone(), &argv)
        }

        fn changes_path(&self) -> PathBuf {
            self.mono.join(&self.cfg.changes_file)
        }

        fn read_vendored(&self, rel: &str) -> String {
            fs::read_to_string(self.mono.join(&self.cfg.local_dir).join(rel)).unwrap()
        }
    }

    // --- Header tests ---

    #[test]
    fn splits_and_rejoins_mit_headers() {
        let jh = js_header();
        let hh = hash_header();
        let xh = html_header();
        let cases: Vec<(&str, &str, &str)> = vec![
            ("", &jh, "import x;\n"),
            ("#!/usr/bin/env node\n", &jh, "run();\n"),
            ("", &hh, "set -e\n"),
            ("#!/usr/bin/env bash\n", &hh, "set -e\n"),
            ("<!doctype html>\n", &xh, "<html></html>\n"),
        ];
        for (prefix, header, rest) in cases {
            let data = format!("{prefix}{header}{rest}");
            let sr = split_header_owned(data.as_bytes());
            assert_eq!(sr.body, format!("{prefix}{rest}").as_bytes());
            assert_eq!(sr.header, header.as_bytes());
            assert_eq!(join_header(&sr.body, &sr.header, sr.line), data.as_bytes());
        }
    }

    #[test]
    fn leaves_third_party_header_untouched() {
        let data = b"// Copyright 2026 Someone Else\nlet x;\n";
        let sr = split_header_owned(data);
        assert_eq!(sr.body, data);
        assert!(sr.header.is_empty());
    }

    // --- TSV parsing & validation tests ---

    #[test]
    fn validates_tsv_rows_and_allows_deleted_and_added_dir_prefixes() {
        let tmp = tempdir::tempdir().unwrap();
        let path = tmp.path().join("local-changes.tsv");
        let base = "a".repeat(40);
        let tree = "b".repeat(40);
        fs::write(
            &path,
            format!(
                "# base\t{base}\ttree\t{tree}\n\
                 promo/\tdeleted\texcluded media\n\
                 web/\tdeleted\tfrontend source excluded\n\
                 web/dist/\tadded\trebuilt frontend\n\
                 src/a.rs\tmodified\twhy\n\
                 src/a.rs\tadded\tdup\n\
                 src/b.rs\trenamed\tbad kind\n\
                 dir/\tmodified\tdir cannot be modified\n\
                 ../c.rs\tadded\tbad rel\n\
                 ./d.rs\tadded\tdot rel\n\
                 e.rs\tdeleted\t-\n"
            ),
        )
        .unwrap();
        let changes = Changes::load(&path).unwrap();
        let errs = changes.errors("upstream").join("\n");
        assert!(errs.contains("duplicate of line 5"), "{errs}");
        assert!(errs.contains("\"renamed\" is not one of"), "{errs}");
        assert!(
            errs.contains("only an `added` or `deleted` row may name a directory"),
            "{errs}"
        );
        assert!(errs.contains("../c.rs): path is not relative"), "{errs}");
        assert!(errs.contains("./d.rs): path is not relative"), "{errs}");
        assert!(errs.contains("e.rs): say why"), "{errs}");
        // promo/, web/, web/dist/ must NOT produce errors
        assert!(!errs.contains("promo/"), "{errs}");
        assert!(!errs.contains("web/"), "{errs}");
        assert!(!errs.contains("web/dist/"), "{errs}");

        // Longest prefix wins
        assert_eq!(changes.row_for("web/src/App.tsx").unwrap().path, "web/");
        assert_eq!(
            changes.row_for("web/dist/index.html").unwrap().path,
            "web/dist/"
        );
    }

    #[test]
    fn offline_test_checks_required_paths() {
        let tmp = tempdir::tempdir().unwrap();
        let path = tmp.path().join("local-changes.tsv");
        let base = "a".repeat(40);
        let tree = "b".repeat(40);
        fs::write(
            &path,
            format!("# base\t{base}\ttree\t{tree}\nweb/\tdeleted\trebuilt\n"),
        )
        .unwrap();
        assert!(run_offline_test(&path, "upstream", &["web/src/App.tsx"]).is_ok());
        assert!(run_offline_test(&path, "upstream", &["missing.py"]).is_err());
    }

    // --- Vendored subdirectory integration tests (Atrium extension pattern) ---

    #[test]
    fn extension_check_passes_and_detects_drift_and_shadowed_stale_rows() {
        let tmp = tempdir::tempdir().unwrap();
        let f = ExtensionFixture::new(tmp.path());
        assert_eq!(f.run(&["check"], true), 0);

        // Unlisted modification fails check
        write_file_str(
            &f.mono.join(&f.cfg.local_dir),
            "server/app.py",
            "def run():\n    return 'hacked'\n",
            false,
        );
        assert_eq!(f.run(&["check"], false), 1);

        // Restore and add a stale row
        write_file_str(
            &f.mono.join(&f.cfg.local_dir),
            "server/app.py",
            "def run():\n    return 'ok'\n",
            false,
        );
        assert_eq!(f.run(&["check"], false), 0);

        let cp = f.changes_path();
        let mut tsv = fs::read_to_string(&cp).unwrap();
        tsv.push_str("server/app.py\tmodified\tstale entry\n");
        fs::write(&cp, tsv).unwrap();
        assert_eq!(f.run(&["check"], false), 1);
    }

    #[test]
    fn extension_sync_merges_skips_excluded_additions_and_emits_watch_hints() {
        let tmp = tempdir::tempdir().unwrap();
        let f = ExtensionFixture::new(tmp.path());

        // Upstream advances:
        // - updates server/app.py (untouched here -> taken)
        // - updates server/paths.py (modified here -> 3-way merged)
        // - deletes server/old.py (untouched here -> deleted)
        // - adds server/new_feature.py (tracked dir -> added)
        // - adds promo/trailer2.bin (under deleted `promo/` -> skipped, NOT written!)
        // - updates web/src/App.tsx & adds web/src/New.tsx (under deleted `web/` -> skipped, triggers watch hint!)
        // - updates pyproject.toml (deleted -> skipped, triggers watch hint!)
        write_file_str(
            &f.up,
            "server/app.py",
            "def run():\n    return 'v2'\n",
            false,
        );
        let up_paths = fs::read_to_string(f.up.join("server/paths.py"))
            .unwrap()
            .replace("TAIL_10 = 10", "TAIL_10 = 100");
        write_file_str(&f.up, "server/paths.py", &up_paths, false);
        fs::remove_file(f.up.join("server/old.py")).unwrap();
        write_file_str(&f.up, "server/new_feature.py", "FEATURE = True\n", false);
        write_file_str(&f.up, "promo/trailer2.bin", "\0VIDEO2\n", false);
        write_file_str(&f.up, "web/src/App.tsx", "export const App = 2;\n", false);
        write_file_str(&f.up, "web/src/New.tsx", "export const New = 1;\n", false);
        write_file_str(
            &f.up,
            "pyproject.toml",
            "[project]\nversion = \"2.0.0\"\n",
            false,
        );
        let target = do_commit(&f.up, "feat: v2 release");

        let report_file = tmp.path().join("sync-report.md");
        let report_s = report_file.to_string_lossy().to_string();
        assert_eq!(f.run(&["sync", "--report", &report_s], true), 0);

        // Taken cleanly
        assert_eq!(
            f.read_vendored("server/app.py"),
            "def run():\n    return 'v2'\n"
        );
        // 3-way merged cleanly keeping local ROOT = '/bundle' and taking TAIL_10 = 100
        let merged = f.read_vendored("server/paths.py");
        assert!(merged.contains("ROOT = '/bundle'"), "{merged}");
        assert!(merged.contains("TAIL_10 = 100"), "{merged}");
        // Deleted cleanly
        assert!(!f.mono.join(&f.cfg.local_dir).join("server/old.py").exists());
        // Added in tracked dir
        assert_eq!(f.read_vendored("server/new_feature.py"), "FEATURE = True\n");
        // Excluded dir additions MUST NOT be written into vendored tree
        assert!(!f
            .mono
            .join(&f.cfg.local_dir)
            .join("promo/trailer2.bin")
            .exists());
        assert!(!f
            .mono
            .join(&f.cfg.local_dir)
            .join("web/src/New.tsx")
            .exists());
        // Prebuilt web/dist/ untouched
        assert_eq!(
            f.read_vendored("web/dist/index.html"),
            "<html>built</html>\n"
        );
        // Base updated
        let tsv = fs::read_to_string(f.changes_path()).unwrap();
        assert!(tsv.contains(&format!("# base\t{target}\ttree\t")), "{tsv}");
        // Watch hints triggered in report
        let report = fs::read_to_string(&report_file).unwrap();
        assert!(report.contains("Rebuild upstream/web/dist/"), "{report}");
        assert!(report.contains("Refresh python locks"), "{report}");
        assert!(
            !report.contains("//tools/license:add"),
            "strip_mit_header=false should not suggest license:add: {report}"
        );
        // Post-sync check is clean!
        assert_eq!(f.run(&["check"], false), 0);
    }

    #[test]
    fn sync_conflicts_and_print_base_and_status_markdown() {
        let tmp = tempdir::tempdir().unwrap();
        let f = ExtensionFixture::new(tmp.path());

        // Conflicting change to server/paths.py
        let up_paths = fs::read_to_string(f.up.join("server/paths.py"))
            .unwrap()
            .replace("ROOT = '/default'", "ROOT = '/upstream-v2'");
        write_file_str(&f.up, "server/paths.py", &up_paths, false);
        let c1 = do_commit(&f.up, "change root path");

        // print-base works
        assert_eq!(f.run(&["print-base", &c1], true), 0);

        // status --markdown computes behind/drift/new accurately
        let st = get_status(&f.mono, &f.cfg, &f.changes_path(), &f.cache, true).unwrap();
        assert_eq!(st.commits, 1);
        assert!(st.drift.is_empty());
        let md1 = status_markdown(&f.cfg, &st, None);
        assert!(
            md1.starts_with("<!-- upstream-watch behind: 1 drift: 0 new: 1 -->"),
            "{md1}"
        );
        assert!(md1.contains(
            "`bazel run //apps/extensions/atrium/vitruvian-demo:track_upstream -- sync`"
        ));

        // Second run with previous body sees new: 0
        let md2 = status_markdown(&f.cfg, &st, Some(&md1));
        assert!(
            md2.starts_with("<!-- upstream-watch behind: 1 drift: 0 new: 0 -->"),
            "{md2}"
        );

        // Dry run does not touch working tree or base
        assert_eq!(f.run(&["sync", "--dry-run"], false), 1);
        let tsv_after_dry = fs::read_to_string(f.changes_path()).unwrap();
        assert!(tsv_after_dry.contains(&format!("# base\t{}\ttree\t", f.base)));

        // Real sync writes conflict markers and exits 1
        assert_eq!(f.run(&["sync"], false), 1);
        let conflicted = f.read_vendored("server/paths.py");
        assert!(conflicted.contains("<<<<<<< this copy"), "{conflicted}");
        assert!(conflicted.contains("ROOT = '/bundle'"), "{conflicted}");
        assert!(conflicted.contains("ROOT = '/upstream-v2'"), "{conflicted}");
    }

    #[test]
    fn whole_repo_copy_with_mit_header_stripping_works() {
        let tmp = tempdir::tempdir().unwrap();
        let up = tmp.path().join("up");
        let mono = tmp.path().join("mono");
        let cache = tmp.path().join("cache");

        init_repo(&up);
        write_file_str(&up, "src/main.js", &body(), false);
        let base = do_commit(&up, "A");
        let base_tree = run_git(&up, &["rev-parse", "HEAD^{tree}"]);

        init_repo(&mono);
        let app = mono.join("apps/web/demo");
        write_file_str(
            &app,
            "src/main.js",
            &format!("{}{}", js_header(), body()),
            false,
        );
        write_file_str(
            &app,
            "upstream/local-changes.tsv",
            &format!("# base\t{base}\ttree\t{base_tree}\nupstream/\tadded\ttracking\n"),
            false,
        );
        do_commit(&mono, "import");

        let cfg = Config {
            upstream_name: "demo".to_string(),
            upstream_url: up.to_string_lossy().to_string(),
            upstream_branch: "main".to_string(),
            local_dir: "apps/web/demo".to_string(),
            changes_file: "apps/web/demo/upstream/local-changes.tsv".to_string(),
            sync_doc: "apps/web/demo/upstream/SYNC.md".to_string(),
            bazel_target: "//apps/web/demo:track_upstream".to_string(),
            cache_slug: "demo".to_string(),
            strip_mit_header: true,
            watch_hints: Vec::new(),
        };

        let root_s = mono.to_string_lossy().to_string();
        let cache_s = cache.to_string_lossy().to_string();
        assert_eq!(
            run_cli(
                cfg.clone(),
                &["--root", &root_s, "--cache", &cache_s, "check"]
            ),
            0
        );

        // Upstream modifies src/main.js -> sync preserves MIT header
        write_file_str(&up, "src/main.js", &format!("{}more();\n", body()), false);
        do_commit(&up, "B");
        assert_eq!(
            run_cli(
                cfg.clone(),
                &["--root", &root_s, "--cache", &cache_s, "sync"]
            ),
            0
        );
        assert_eq!(
            fs::read_to_string(app.join("src/main.js")).unwrap(),
            format!("{}{}more();\n", js_header(), body())
        );
        assert_eq!(
            run_cli(
                cfg,
                &[
                    "--root",
                    &root_s,
                    "--cache",
                    &cache_s,
                    "--no-fetch",
                    "check"
                ]
            ),
            0
        );
    }

    #[test]
    fn watch_hint_respects_exclude_prefixes() {
        let hint = WatchHint {
            prefix: "server/".to_string(),
            exclude_prefixes: vec!["server/providers/".to_string()],
            message: "check server.mjs".to_string(),
        };
        assert!(hint.matches("server/index.js"));
        assert!(!hint.matches("server/providers/flights.js"));
        assert!(!hint.matches("src/main.js"));

        let exact_hint = WatchHint {
            prefix: "pyproject.toml".to_string(),
            exclude_prefixes: Vec::new(),
            message: "relock".to_string(),
        };
        assert!(exact_hint.matches("pyproject.toml"));
        assert!(!exact_hint.matches("pyproject.toml.bak"));
    }

    #[test]
    fn reanchors_base_by_tree_when_upstream_rewrites_history() {
        let tmp = tempdir::tempdir().unwrap();
        let f = ExtensionFixture::new(tmp.path());

        // Amend upstream's initial commit (different commit SHA, identical tree SHA!)
        run_git(
            &f.up,
            &["commit", "--amend", "-q", "-m", "rewritten initial"],
        );
        write_file_str(
            &f.up,
            "server/app.py",
            "def run():\n    return 'v2'\n",
            false,
        );
        do_commit(&f.up, "after rewrite");

        let st = get_status(&f.mono, &f.cfg, &f.changes_path(), &f.cache, false).unwrap();
        assert!(st.reanchored, "expected reanchor by tree SHA");
        assert_eq!(st.commits, 1);
        assert!(st.drift.is_empty());
    }
}
