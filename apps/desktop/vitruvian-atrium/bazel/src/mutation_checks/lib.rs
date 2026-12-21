// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

pub mod mutations;
pub use mutations::{Mutation, MUTATIONS};

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn stale_fixtures(root: &Path) -> Vec<String> {
    stale_fixtures_for(root, MUTATIONS)
}

pub fn stale_fixtures_for(root: &Path, mutations: &[Mutation]) -> Vec<String> {
    let mut problems = Vec::new();
    for m in mutations {
        let path = root.join(m.relative);
        let content = match std::fs::read_to_string(&path) {
            Ok(c) => c,
            Err(_) => {
                problems.push(format!(
                    "{}: {} is not there (a new file must also be in the test's data)",
                    m.name, m.relative
                ));
                continue;
            }
        };
        let found = content.matches(m.before).count();
        if found != 1 {
            problems.push(format!(
                "{}: {} holds the quoted text {} times, not once",
                m.name, m.relative, found
            ));
        } else if m.before == m.after {
            problems.push(format!("{}: the mutation changes nothing", m.name));
        }
    }
    problems
}

/// The suites `Tests/TestGroups.swift` lists in `names`, in order.
pub fn suite_names(test_groups_source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_names = false;
    for line in test_groups_source.lines() {
        if !in_names {
            in_names = line.contains("static let names = [");
            continue;
        }
        if line.trim_start().starts_with(']') {
            break;
        }
        let mut parts = line.split('"');
        if let (Some(_), Some(name), Some(_)) = (parts.next(), parts.next(), parts.next()) {
            names.push(name.to_string());
        }
    }
    names
}

/// The body of one suite's entry in `TestGroups.all(_:)`: from its
/// `("name", {` to the next entry, or the end of the list.
fn suite_body<'a>(test_groups_source: &'a str, suite: &str) -> Option<&'a str> {
    let opening = format!("(\"{}\", {{", suite);
    let start = test_groups_source.find(&opening)? + opening.len();
    let rest = &test_groups_source[start..];
    let mut end = rest.len();
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let next_entry = trimmed.starts_with("(\"") && trimmed.contains("\", {");
        if offset > 0 && (next_entry || trimmed.starts_with(']')) {
            end = offset;
            break;
        }
        offset += line.len();
    }
    Some(&rest[..end])
}

/// Each identifier in Swift source that starts with a capital letter: the
/// types (and a few constants) a piece of test code names.
fn capitalized_identifiers(source: &str) -> std::collections::BTreeSet<&str> {
    let mut found = std::collections::BTreeSet::new();
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let preceded_by_dot = start > 0 && bytes[start - 1] == b'.';
            if b.is_ascii_uppercase() && !preceded_by_dot {
                found.insert(&source[start..i]);
            }
        } else {
            i += 1;
        }
    }
    found
}

/// The types a Swift file declares or extends.
fn declared_types(source: &str) -> Vec<&str> {
    let mut types = Vec::new();
    for line in source.lines() {
        let mut words = line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        while let Some(word) = words.next() {
            if matches!(word, "enum" | "struct" | "class" | "actor" | "extension") {
                if let Some(name) = words.find(|w| !w.is_empty()) {
                    if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                        types.push(name);
                    }
                }
                break;
            }
        }
    }
    types
}

fn swift_files(dir: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            swift_files(&path, into);
        } else if path.extension().map(|e| e == "swift").unwrap_or(false) {
            into.push(path);
        }
    }
}

/// A Swift string literal as it prints: its text between interpolations.
/// Literals joined by `+` count as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub pieces: Vec<String>,
}

impl Template {
    /// Whether some value of the interpolations makes this literal print a
    /// line holding `text`, with most of `text` its own words: at least 8
    /// characters and three tenths of it, so `"\(label)"` claims nothing.
    pub fn could_print(&self, text: &str) -> bool {
        if self.pieces.iter().any(|p| p.contains(text)) {
            return true;
        }
        // A message put together from several literals (a case's name, then
        // its step's) holds one of them whole, a good part of its length.
        let length = text.chars().count();
        let part = std::cmp::max(16, (length * 4 + 9) / 10);
        if self
            .pieces
            .iter()
            .any(|p| p.len() >= part && text.contains(p.as_str()) && p.chars().count() >= part)
        {
            return true;
        }
        if self.pieces.len() < 2 {
            return false;
        }
        let wanted: Vec<char> = text.chars().collect();
        let needed = std::cmp::max(8, (wanted.len() * 3 + 9) / 10);
        // Cheap first: the text holds a whole piece, or starts or ends
        // with eight characters of one.
        let head: String = wanted.iter().take(8).collect();
        let tail: String = wanted[wanted.len().saturating_sub(8)..].iter().collect();
        let touches = self.pieces.iter().any(|p| {
            (p.len() >= 4 && text.contains(p.as_str()) && p.chars().count() >= 4)
                || (wanted.len() >= 8 && (p.contains(&head) || p.contains(&tail)))
        });
        if !touches {
            return false;
        }
        // Each piece in order, a wildcard between two: a state is a place in
        // that sequence, and each holds the most literal characters matched.
        let mut pattern: Vec<Option<char>> = Vec::new();
        for (i, piece) in self.pieces.iter().enumerate() {
            if i > 0 {
                pattern.push(None);
            }
            pattern.extend(piece.chars().map(Some));
        }
        let states = pattern.len() + 1;
        let close = |scores: &mut Vec<Option<usize>>| {
            for s in 0..pattern.len() {
                if pattern[s].is_none() {
                    if let Some(v) = scores[s] {
                        if scores[s + 1].map(|w| w < v).unwrap_or(true) {
                            scores[s + 1] = Some(v);
                        }
                    }
                }
            }
        };
        // The text may start anywhere in the line.
        let mut scores: Vec<Option<usize>> = vec![Some(0); states];
        for &c in &wanted {
            let mut next: Vec<Option<usize>> = vec![None; states];
            for s in 0..pattern.len() {
                let Some(v) = scores[s] else { continue };
                let (target, gain) = match pattern[s] {
                    Some(p) if p == c => (s + 1, 1),
                    Some(_) => continue,
                    None => (s, 0),
                };
                if next[target].map(|w| w < v + gain).unwrap_or(true) {
                    next[target] = Some(v + gain);
                }
            }
            close(&mut next);
            scores = next;
        }
        scores.into_iter().flatten().max().unwrap_or(0) >= needed
    }
}

/// Reads one literal whose opening quote ends just before `i`, up to its
/// closing quote (`"` or `"""`). Returns the literal and where it ends.
fn read_literal(chars: &[char], mut i: usize, multiline: bool) -> (Template, usize) {
    let mut pieces = vec![String::new()];
    while i < chars.len() {
        let c = chars[i];
        if c == '"' && (!multiline || chars[i..].starts_with(&['"', '"', '"'])) {
            return (Template { pieces }, i + if multiline { 3 } else { 1 });
        }
        if c == '\n' && !multiline {
            break;
        }
        if c == '\\' && i + 1 < chars.len() {
            let e = chars[i + 1];
            i += 2;
            match e {
                '(' => {
                    // Skip the interpolated expression, strings in it included.
                    let mut depth = 1;
                    while i < chars.len() && depth > 0 {
                        match chars[i] {
                            '(' => depth += 1,
                            ')' => depth -= 1,
                            '"' => {
                                let (_, end) = read_literal(chars, i + 1, false);
                                i = end;
                                continue;
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                    pieces.push(String::new());
                }
                'u' if i < chars.len() && chars[i] == '{' => {
                    let close = chars[i..].iter().position(|&c| c == '}').map(|p| i + p);
                    if let Some(close) = close {
                        let hex: String = chars[i + 1..close].iter().collect();
                        if let Some(ch) =
                            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                        {
                            pieces.last_mut().unwrap().push(ch);
                        }
                        i = close + 1;
                    }
                }
                'n' => pieces.last_mut().unwrap().push('\n'),
                't' => pieces.last_mut().unwrap().push('\t'),
                '0' => pieces.last_mut().unwrap().push('\0'),
                '\n' if multiline => {}
                other => pieces.last_mut().unwrap().push(other),
            }
            continue;
        }
        pieces.last_mut().unwrap().push(c);
        i += 1;
    }
    (Template { pieces }, i)
}

/// Every string literal in Swift source, comments left out, with literals
/// joined by `+` read as one.
pub fn string_templates(source: &str) -> Vec<Template> {
    let chars: Vec<char> = source.chars().collect();
    let mut templates = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i..].starts_with(&['/', '/']) {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if chars[i..].starts_with(&['/', '*']) {
            i += 2;
            while i < chars.len() && !chars[i..].starts_with(&['*', '/']) {
                i += 1;
            }
            i += 2;
            continue;
        }
        if chars[i] != '"' {
            i += 1;
            continue;
        }
        let multiline = chars[i..].starts_with(&['"', '"', '"']);
        let (mut template, mut end) =
            read_literal(&chars, i + if multiline { 3 } else { 1 }, multiline);
        loop {
            let mut j = end;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j >= chars.len() || chars[j] != '+' {
                break;
            }
            j += 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j >= chars.len() || chars[j] != '"' || chars[j..].starts_with(&['"', '"', '"']) {
                break;
            }
            let (next, next_end) = read_literal(&chars, j + 1, false);
            let mut pieces = next.pieces.into_iter();
            if let Some(first) = pieces.next() {
                template.pieces.last_mut().unwrap().push_str(&first);
            }
            template.pieces.extend(pieces);
            end = next_end;
        }
        templates.push(template);
        i = end;
    }
    templates
}

/// Mutations whose run could never detect them however good the test: one
/// that names a suite `Tests/TestGroups.swift` does not have (the run then
/// starts no suite at all and aborts), one whose diagnostic no test prints,
/// or one whose diagnostic lives only in tests its suite never runs (the
/// suite then passes untouched). Each of these once reported a strong test
/// as `NOT CAUGHT` for weeks.
///
/// Which tests a suite runs is read from the source: the types its entry in
/// `TestGroups.all(_:)` names, then every type the files declaring those
/// name, and so on. It errs towards reachable, so a problem here is real.
pub fn misaimed_fixtures(root: &Path) -> Vec<String> {
    misaimed_fixtures_for(root, MUTATIONS)
}

pub fn misaimed_fixtures_for(root: &Path, mutations: &[Mutation]) -> Vec<String> {
    let tests_dir = root.join("Tests");
    let groups_path = tests_dir.join("TestGroups.swift");
    let Ok(groups) = std::fs::read_to_string(&groups_path) else {
        return vec![format!(
            "Tests/TestGroups.swift is not there (it must also be in the test's data)"
        )];
    };
    let suites = suite_names(&groups);

    let mut paths = Vec::new();
    swift_files(&tests_dir, &mut paths);
    let files: Vec<(PathBuf, String)> = paths
        .into_iter()
        .filter(|p| *p != groups_path)
        .filter_map(|p| std::fs::read_to_string(&p).ok().map(|s| (p, s)))
        .collect();
    let messages: Vec<Vec<Template>> = files.iter().map(|(_, s)| string_templates(s)).collect();
    // Each file's literal text, a NUL between two, so no match spans two.
    let whole_text: Vec<String> = messages
        .iter()
        .map(|templates| {
            templates
                .iter()
                .flat_map(|t| t.pieces.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join("\0")
        })
        .collect();
    let mut declaring: std::collections::BTreeMap<&str, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (index, (_, source)) in files.iter().enumerate() {
        for name in declared_types(source) {
            declaring.entry(name).or_default().push(index);
        }
    }

    // Read once: what each file names.
    let names: Vec<Vec<&str>> = files
        .iter()
        .map(|(_, source)| capitalized_identifiers(source).into_iter().collect())
        .collect();
    let reachable_from = |suite: &str| -> Vec<bool> {
        let mut reached = vec![false; files.len()];
        let mut queue: Vec<&str> = suite_body(&groups, suite)
            .map(|body| capitalized_identifiers(body).into_iter().collect())
            .unwrap_or_default();
        let mut seen: std::collections::BTreeSet<&str> = queue.iter().copied().collect();
        while let Some(name) = queue.pop() {
            for &index in declaring.get(name).map(|v| v.as_slice()).unwrap_or(&[]) {
                if reached[index] {
                    continue;
                }
                reached[index] = true;
                for &next in &names[index] {
                    if seen.insert(next) {
                        queue.push(next);
                    }
                }
            }
        }
        reached
    };
    let mut reach: std::collections::BTreeMap<&str, Vec<bool>> = std::collections::BTreeMap::new();

    let mut problems = Vec::new();
    for m in mutations {
        if !suites.iter().any(|s| s == m.group) {
            problems.push(format!(
                "{}: its group {:?} is not a suite in Tests/TestGroups.swift",
                m.name, m.group
            ));
            continue;
        }
        let reached = reach
            .entry(m.group)
            .or_insert_with(|| reachable_from(m.group));
        // Most diagnostics are some literal's text, found in one search of a
        // file's strings; the slower reading of interpolations is for the rest.
        let whole = |i: usize| whole_text[i].contains(m.diagnostic);
        let pieced = |i: usize| messages[i].iter().any(|t| t.could_print(m.diagnostic));
        if (0..files.len()).any(|i| reached[i] && whole(i))
            || (0..files.len()).any(|i| reached[i] && pieced(i))
        {
            continue;
        }
        let holders: Vec<usize> = (0..files.len())
            .filter(|&i| whole(i) || pieced(i))
            .collect();
        if holders.is_empty() {
            problems.push(format!(
                "{}: no test under Tests/ prints its diagnostic {:?}",
                m.name, m.diagnostic
            ));
            continue;
        }
        let held_in: Vec<String> = holders
            .iter()
            .map(|&i| {
                files[i]
                    .0
                    .strip_prefix(root)
                    .unwrap_or(&files[i].0)
                    .display()
                    .to_string()
            })
            .collect();
        problems.push(format!(
            "{}: its diagnostic is in {}, which the {:?} suite never runs",
            m.name,
            held_in.join(", "),
            m.group
        ));
    }
    problems
}

pub fn check(root: &Path) -> i32 {
    let problems = stale_fixtures(root);
    if !problems.is_empty() {
        eprintln!(
            "These mutations in mutation_checks no longer match the source they quote.\n\
             Update each to plant the same regression in the code as it is now:\n  {}",
            problems.join("\n  ")
        );
        return 1;
    }
    let misaimed = misaimed_fixtures(root);
    if !misaimed.is_empty() {
        eprintln!(
            "These mutations in mutation_checks could never be detected: each must name the \
             suite that runs its test, and the words that test prints when it fails:\n  {}",
            misaimed.join("\n  ")
        );
        return 1;
    }
    println!(
        "MUTATION FIXTURES OK ({} mutations match their source and their test)",
        MUTATIONS.len()
    );
    0
}

pub fn run(
    workspace: &Path,
    bazel_flags: &[String],
    test_arguments: &[String],
    timeout_secs: u64,
) -> Result<(i32, String), String> {
    let unit_tests = "//apps/desktop/vitruvian-atrium:unit_tests";
    let mut cmd = Command::new("bazel");
    cmd.arg("test")
        .arg("--config=macos-app")
        .arg("--nocache_test_results")
        .arg("--test_output=all");
    for flag in bazel_flags {
        cmd.arg(flag);
    }
    for arg in test_arguments {
        cmd.arg(format!("--test_arg={}", arg));
    }
    cmd.arg(unit_tests);
    cmd.current_dir(workspace);
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    let child = cmd
        .spawn()
        .map_err(|e| format!("failed to start bazel: {}", e))?;

    let output = if timeout_secs > 0 {
        let start = std::time::Instant::now();
        let limit = std::time::Duration::from_secs(timeout_secs);
        let result = child.wait_with_output();
        if start.elapsed() > limit {
            return Err("Mutation run timed out; this is not a detected regression".to_string());
        }
        result.map_err(|e| format!("failed to wait for bazel: {}", e))?
    } else {
        child
            .wait_with_output()
            .map_err(|e| format!("failed to wait for bazel: {}", e))?
    };

    let combined = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    let code = output.status.code().unwrap_or(1);
    Ok((code, combined))
}

/// One slice of the mutations: mutation `i` (in `MUTATIONS` order) belongs
/// to shard `i % count`. The whole list is `Shard::ALL`.
///
/// The list outgrew one CI job: 586 mutations at about 105 s each is some
/// 17 hours, and a macOS job may run for 5.5. Each scheduled run takes one
/// shard, so every mutation still runs, a shard at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shard {
    pub index: usize,
    pub count: usize,
}

impl Shard {
    pub const ALL: Shard = Shard { index: 0, count: 1 };

    /// Reads `K/N`, with `0 <= K < N`.
    pub fn parse(text: &str) -> Result<Shard, String> {
        let (k, n) = text
            .split_once('/')
            .ok_or_else(|| format!("--shard takes K/N, not {:?}", text))?;
        let index: usize = k
            .trim()
            .parse()
            .map_err(|_| format!("--shard: {:?} is not a number", k))?;
        let count: usize = n
            .trim()
            .parse()
            .map_err(|_| format!("--shard: {:?} is not a number", n))?;
        if count == 0 || index >= count {
            return Err(format!(
                "--shard {}/{}: K must be at least 0 and less than N",
                index, count
            ));
        }
        Ok(Shard { index, count })
    }

    pub fn holds(&self, position: usize) -> bool {
        position % self.count == self.index
    }

    pub fn select<'a>(&self, mutations: &'a [Mutation]) -> Vec<&'a Mutation> {
        mutations
            .iter()
            .enumerate()
            .filter(|(i, _)| self.holds(*i))
            .map(|(_, m)| m)
            .collect()
    }
}

/// The lines of a test run that say what failed: each failed check
/// (`File.swift:LINE: message`), each suite marked FAILED, and how the test
/// binary ended. The run's raw tail is mostly Bazel's progress on stderr,
/// which buries these (the 2026-11-22 run showed none of them).
pub fn failure_lines(output: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in output.lines() {
        let line = line.trim_end();
        let is_check = line.contains(".swift:")
            && line
                .split(".swift:")
                .nth(1)
                .map(|rest| {
                    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
                    digits > 0 && rest[digits..].starts_with(": ")
                })
                .unwrap_or(false)
            && !line.contains("warning:")
            && !line.contains("error:")
            && !line.contains("note:");
        let is_suite = line.contains(": FAILED (");
        let is_end = line.contains("the test binary was killed by signal")
            || line.contains("the test binary exited with status")
            || line.contains("suites reported a result")
            || line.contains("Fatal error")
            || line.contains("uncaught exception")
            || line.starts_with("crash report:");
        if (is_check || is_suite || is_end) && !lines.iter().any(|l| l == line) {
            lines.push(line.to_string());
        }
    }
    lines
}

fn tail(text: &str, chars: usize) -> String {
    let skip = text.chars().count().saturating_sub(chars);
    text.chars().skip(skip).collect()
}

/// Whether a mutated run failed the way its mutation says it must.
pub fn detected(status: i32, output: &str, diagnostic: &str) -> bool {
    status == 3 && output.contains("TESTS FAILED") && output.contains(diagnostic)
}

pub fn run_mutation_suite(
    workspace: &Path,
    root: &Path,
    bazel_flags: &[String],
    shard: Shard,
    only: &[String],
) -> Result<(), String> {
    let paths: std::collections::BTreeSet<&str> = MUTATIONS.iter().map(|m| m.relative).collect();
    let output = Command::new("git")
        .args(["status", "--porcelain", "--"])
        .args(paths.iter())
        .current_dir(root)
        .output()
        .map_err(|e| format!("git status failed: {}", e))?;
    let dirty = String::from_utf8_lossy(&output.stdout);
    if !dirty.is_empty() {
        return Err(format!(
            "Commit or stash these first; the checks edit them in place:\n{}",
            dirty
        ));
    }

    let stale = stale_fixtures(root);
    if !stale.is_empty() {
        return Err(format!(
            "Mutation fixtures need updating:\n  {}",
            stale.join("\n  ")
        ));
    }
    let mut selected = shard.select(MUTATIONS);
    if !only.is_empty() {
        if let Some(unknown) = only
            .iter()
            .find(|n| !MUTATIONS.iter().any(|m| m.name == n.as_str()))
        {
            return Err(format!("--only: no mutation is named {:?}", unknown));
        }
        selected.retain(|m| only.iter().any(|n| n == m.name));
        println!(
            "Only {} of {} mutations, by name",
            selected.len(),
            MUTATIONS.len()
        );
    }
    if shard != Shard::ALL {
        println!(
            "Shard {}/{}: {} of {} mutations",
            shard.index,
            shard.count,
            selected.len(),
            MUTATIONS.len()
        );
    }

    // A mutation that names no suite, or words no test of its suite prints,
    // cannot be detected: it is reported without spending a run on it.
    let picked: Vec<Mutation> = selected.iter().map(|m| **m).collect();
    let total = selected.len();
    let misaimed = misaimed_fixtures_for(root, &picked);
    let mut missed: Vec<String> = Vec::new();
    for problem in &misaimed {
        println!("NOT CAUGHT: {}", problem);
    }
    selected.retain(|m| {
        let aimed = !misaimed
            .iter()
            .any(|p| p.starts_with(&format!("{}: ", m.name)));
        if !aimed {
            missed.push(m.name.to_string());
        }
        aimed
    });

    println!("Checking the unmodified baseline…");
    let (status, output_text) = run(workspace, bazel_flags, &[], 3600)?;
    if status != 0 || !output_text.contains("TESTS OK") {
        return Err(format!(
            "Baseline failed:\n{}\n{}",
            failure_lines(&output_text).join("\n"),
            tail(&output_text, 12000)
        ));
    }

    // Keep going past a mutation that is not caught, so one run names every
    // weak test in its shard rather than one a week.
    for m in &selected {
        let path = root.join(m.relative);
        let original = std::fs::read_to_string(&path)
            .map_err(|e| format!("failed to read {}: {}", m.relative, e))?;
        if original.matches(m.before).count() != 1 {
            return Err(format!("Mutation fixture needs updating: {}", m.name));
        }
        println!("Checking: {}…", m.name);
        let mutated = original.replacen(m.before, m.after, 1);
        std::fs::write(&path, &mutated)
            .map_err(|e| format!("failed to write {}: {}", m.relative, e))?;

        let result = run(
            workspace,
            bazel_flags,
            &[format!("--suite={}", m.group)],
            1800,
        );

        std::fs::write(&path, &original)
            .map_err(|e| format!("failed to restore {}: {}", m.relative, e))?;

        let (status, output_text) = result?;
        if detected(status, &output_text, m.diagnostic) {
            println!("DETECTED: {}", m.name);
            continue;
        }
        let failures = failure_lines(&output_text);
        println!("NOT CAUGHT: {}", m.name);
        println!("  expected a failure containing: {}", m.diagnostic);
        println!("  bazel exit status: {}", status);
        if failures.is_empty() {
            println!("  no failed check was reported; the end of the run:");
            println!("{}", tail(&output_text, 4000));
        } else {
            println!("  what failed instead:");
            for line in &failures {
                println!("    {}", line);
            }
        }
        missed.push(m.name.to_string());
    }

    if !missed.is_empty() {
        return Err(format!(
            "{} of {} mutations were not caught by their intended assertion:\n  {}",
            missed.len(),
            total,
            missed.join("\n  ")
        ));
    }
    println!("MUTATION CHECKS OK ({} regressions detected)", total);
    Ok(())
}

pub fn run_cli(args: &[String]) -> i32 {
    if args.first().map(|s| s.as_str()) == Some("--check") {
        if args.len() != 3 || args.get(1).map(|s| s.as_str()) != Some("--app-dir") {
            eprintln!("usage: mutation_checks --check --app-dir <folder>");
            return 1;
        }
        return check(Path::new(&args[2]));
    }

    let workspace = std::env::var("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            Path::new(file!())
                .canonicalize()
                .unwrap_or_default()
                .ancestors()
                .nth(5)
                .unwrap_or(Path::new("."))
                .to_path_buf()
        });
    let root = workspace.join("apps/desktop/vitruvian-atrium");
    let mut shard = Shard::ALL;
    let mut bazel_flags: Vec<String> = Vec::new();
    let mut only: Vec<String> = Vec::new();
    for arg in args {
        if let Some(name) = arg.strip_prefix("--only=") {
            only.push(name.to_string());
        } else if let Some(value) = arg.strip_prefix("--shard=") {
            match Shard::parse(value) {
                Ok(s) => shard = s,
                Err(e) => {
                    eprintln!("{}", e);
                    return 1;
                }
            }
        } else {
            bazel_flags.push(arg.clone());
        }
    }

    match run_mutation_suite(&workspace, &root, &bazel_flags, shard, &only) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn make_temp_dir() -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "mutation_checks_test_{}_{}",
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("failed to create temp dir");
        dir
    }

    #[test]
    fn stale_fixtures_valid() {
        let dir = make_temp_dir();
        fs::write(dir.join("src.swift"), "prefix BEFORE_TEXT suffix").unwrap();

        let mutations = &[Mutation {
            name: "test mutation",
            group: "test",
            relative: "src.swift",
            before: "BEFORE_TEXT",
            after: "AFTER_TEXT",
            diagnostic: "should fail",
        }];

        let problems = stale_fixtures_for(&dir, mutations);
        assert!(
            problems.is_empty(),
            "expected no problems, got: {:?}",
            problems
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_fixtures_missing_file() {
        let dir = make_temp_dir();

        let mutations = &[Mutation {
            name: "missing file mutation",
            group: "test",
            relative: "does_not_exist.swift",
            before: "anything",
            after: "something",
            diagnostic: "irrelevant",
        }];

        let problems = stale_fixtures_for(&dir, mutations);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("is not there"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_fixtures_zero_occurrences() {
        let dir = make_temp_dir();
        fs::write(dir.join("src.swift"), "nothing matching here").unwrap();

        let mutations = &[Mutation {
            name: "zero match",
            group: "test",
            relative: "src.swift",
            before: "NONEXISTENT",
            after: "REPLACEMENT",
            diagnostic: "irrelevant",
        }];

        let problems = stale_fixtures_for(&dir, mutations);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("0 times"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_fixtures_two_occurrences() {
        let dir = make_temp_dir();
        fs::write(dir.join("src.swift"), "TEXT TEXT").unwrap();

        let mutations = &[Mutation {
            name: "two matches",
            group: "test",
            relative: "src.swift",
            before: "TEXT",
            after: "OTHER",
            diagnostic: "irrelevant",
        }];

        let problems = stale_fixtures_for(&dir, mutations);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("2 times"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_fixtures_before_equals_after() {
        let dir = make_temp_dir();
        fs::write(dir.join("src.swift"), "some SAME text").unwrap();

        let mutations = &[Mutation {
            name: "noop mutation",
            group: "test",
            relative: "src.swift",
            before: "SAME",
            after: "SAME",
            diagnostic: "irrelevant",
        }];

        let problems = stale_fixtures_for(&dir, mutations);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("changes nothing"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_check_missing_app_dir_arg() {
        let code = run_cli(&["--check".to_string()]);
        assert_eq!(code, 1);
    }

    #[test]
    fn cli_check_wrong_second_arg() {
        let code = run_cli(&[
            "--check".to_string(),
            "--wrong".to_string(),
            "/tmp".to_string(),
        ]);
        assert_eq!(code, 1);
    }

    #[test]
    fn mutations_count() {
        assert_eq!(
            MUTATIONS.len(),
            603,
            "expected 603 mutations from the Python source"
        );
    }

    #[test]
    fn mutations_first_entry() {
        let first = &MUTATIONS[0];
        assert_eq!(first.name, "call audio protection is absent by default");
        assert_eq!(first.group, "mixer");
        assert_eq!(
            first.relative,
            "Sources/VitruvianAtrium/Core/Audio/MixerRoutingSupport.swift"
        );
    }

    #[test]
    fn mutations_last_entry() {
        let last = &MUTATIONS[MUTATIONS.len() - 1];
        assert_eq!(
            last.name,
            "capturing the Spaces drag refuses the middle button"
        );
        assert_eq!(last.group, "pointer-input");
    }

    #[test]
    fn mutations_no_empty_names() {
        for m in MUTATIONS {
            assert!(!m.name.is_empty(), "mutation has empty name");
            assert!(!m.group.is_empty(), "mutation {} has empty group", m.name);
            assert!(
                !m.relative.is_empty(),
                "mutation {} has empty relative",
                m.name
            );
            assert!(
                !m.diagnostic.is_empty(),
                "mutation {} has empty diagnostic",
                m.name
            );
        }
    }

    #[test]
    fn mutations_unique_names() {
        let mut seen = std::collections::HashSet::new();
        for m in MUTATIONS {
            assert!(seen.insert(m.name), "duplicate mutation name: {}", m.name);
        }
    }

    #[test]
    fn shard_parse_accepts_k_of_n() {
        assert_eq!(Shard::parse("0/1"), Ok(Shard::ALL));
        assert_eq!(Shard::parse("3/4"), Ok(Shard { index: 3, count: 4 }));
    }

    #[test]
    fn shard_parse_refuses_out_of_range_and_garbage() {
        for bad in ["4/4", "0/0", "1", "a/2", "1/b", "-1/2", ""] {
            assert!(Shard::parse(bad).is_err(), "accepted {:?}", bad);
        }
    }

    #[test]
    fn shards_cover_every_mutation_exactly_once() {
        for count in [1, 2, 4, 7] {
            let mut seen = std::collections::HashMap::new();
            for index in 0..count {
                for m in (Shard { index, count }).select(MUTATIONS) {
                    *seen.entry(m.name).or_insert(0) += 1;
                }
            }
            assert_eq!(seen.len(), MUTATIONS.len(), "{} shards miss some", count);
            assert!(
                seen.values().all(|&n| n == 1),
                "{} shards repeat some",
                count
            );
        }
    }

    #[test]
    fn shards_are_even() {
        let count = 4;
        let sizes: Vec<usize> = (0..count)
            .map(|index| Shard { index, count }.select(MUTATIONS).len())
            .collect();
        assert!(sizes.iter().max().unwrap() - sizes.iter().min().unwrap() <= 1);
    }

    #[test]
    fn cli_refuses_a_bad_shard() {
        assert_eq!(run_cli(&["--shard=5/4".to_string()]), 1);
    }

    #[test]
    fn failure_lines_keep_checks_suites_and_endings() {
        let output = "\
(15:56:21) INFO: From Compiling Swift module //apps/desktop/vitruvian-atrium:VitruvianAtriumServices:
Sources/VitruvianAtrium/Services/PointerTapRunLoop.swift:51:13: warning: mutation of captured var
recording: FAILED (212 checks, 3.10s)
/private/var/tmp/Tests/RecorderWriterTests.swift:34: recorder writer fixture failed: boom
/private/var/tmp/Tests/RecorderWriterTests.swift:34: recorder writer fixture failed: boom
the test binary was killed by signal 6
TESTS FAILED: the failed checks are listed under their suites above
(15:56:34) [47 / 48] 1 / 1 tests, 1 failed;  1 action
";
        assert_eq!(
            failure_lines(output),
            vec![
                "recording: FAILED (212 checks, 3.10s)",
                "/private/var/tmp/Tests/RecorderWriterTests.swift:34: recorder writer fixture failed: boom",
                "the test binary was killed by signal 6",
            ]
        );
    }

    #[test]
    fn detected_needs_status_3_the_summary_and_the_diagnostic() {
        let out = "x.swift:1: writer dropped required microphone fixture sample\nTESTS FAILED: …";
        let diag = "writer dropped required microphone fixture sample";
        assert!(detected(3, out, diag));
        assert!(!detected(1, out, diag));
        assert!(!detected(3, "TESTS FAILED", diag));
        assert!(!detected(
            3,
            "writer dropped required microphone fixture sample",
            diag
        ));
    }

    #[test]
    fn tail_keeps_the_last_characters() {
        assert_eq!(tail("abcdef", 3), "def");
        assert_eq!(tail("ab", 3), "ab");
        assert_eq!(tail("é€ab", 3), "€ab");
    }

    #[test]
    fn suite_names_reads_the_names_list() {
        let source = "enum TestGroups {\n    nonisolated static let names = [\n        \"harness\",\n        \"notch\",\n    ]\n}\n";
        assert_eq!(suite_names(source), vec!["harness", "notch"]);
    }

    #[test]
    fn string_templates_read_interpolations_joins_and_escapes() {
        let source = concat!(
            "let a = \"plain \\\"quoted\\\" text\" // \"a comment\"\n",
            "suite.expect(x, \"\\(label) and \\(f(\"inner\")): done\")\n",
            "suite.expect(y, \"first half, \"\n    + \"second half\")\n",
        );
        let pieces: Vec<Vec<String>> = string_templates(source)
            .into_iter()
            .map(|t| t.pieces)
            .collect();
        assert_eq!(
            pieces,
            vec![
                vec!["plain \"quoted\" text".to_string()],
                vec!["".to_string(), " and ".to_string(), ": done".to_string()],
                vec!["first half, second half".to_string()],
            ]
        );
    }

    #[test]
    fn a_template_prints_its_own_words_with_any_interpolation() {
        let label = Template {
            pieces: vec![
                "".into(),
                ": only usable catalog coverage clears a warning".into(),
            ],
        };
        assert!(label
            .could_print("manifest 404 missing: only usable catalog coverage clears a warning"));
        assert!(label.could_print("only usable catalog coverage"));
        assert!(!label.could_print("a different sentence altogether, with nothing in common"));
        // An interpolation alone claims nothing.
        let bare = Template {
            pieces: vec!["".into(), "".into()],
        };
        assert!(!bare.could_print("anything at all may be put in here"));
        // A step's words put after its case's name, from two literals.
        let step = Template {
            pieces: vec!["narrowed without changing selection".into()],
        };
        assert!(step.could_print("previews search/narrowed without changing selection"));
    }

    fn app_with(tests: &[(&str, &str)]) -> PathBuf {
        let dir = make_temp_dir();
        fs::create_dir_all(dir.join("Tests")).unwrap();
        fs::write(
            dir.join("Tests/TestGroups.swift"),
            "enum TestGroups {\n    nonisolated static let names = [\n        \"alpha\",\n        \"beta\",\n    ]\n    static func all(_ suite: TestSuite) -> [(String, () -> Void)] {\n        [\n            (\"alpha\", { AlphaTests.run(suite) }),\n            (\"beta\", { BetaTests.run(suite) }),\n        ]\n    }\n}\n",
        )
        .unwrap();
        for (file, text) in tests {
            fs::write(dir.join("Tests").join(file), text).unwrap();
        }
        dir
    }

    fn aimed(name: &'static str, group: &'static str, diagnostic: &'static str) -> Mutation {
        Mutation {
            name,
            group,
            relative: "x.swift",
            before: "a",
            after: "b",
            diagnostic,
        }
    }

    #[test]
    fn misaimed_names_each_mutation_its_run_could_never_detect() {
        let dir = app_with(&[
            ("AlphaTests.swift", "enum AlphaTests {\n    static func run(_ suite: TestSuite) {\n        HelperChecks.run(suite)\n        suite.expect(false, \"alpha holds\")\n    }\n}\n"),
            ("HelperChecks.swift", "enum HelperChecks {\n    static func run(_ suite: TestSuite) { suite.expect(false, \"the helper holds\") }\n}\n"),
            ("BetaTests.swift", "enum BetaTests {\n    static func run(_ suite: TestSuite) { suite.expect(false, \"beta holds\") }\n}\n"),
        ]);
        let mutations = [
            aimed("fine", "alpha", "alpha holds"),
            aimed("reached through a helper", "alpha", "the helper holds"),
            aimed("no such suite", "gamma", "alpha holds"),
            aimed("words no test prints", "alpha", "nothing says this"),
            aimed("the other suite's test", "alpha", "beta holds"),
        ];
        let problems = misaimed_fixtures_for(&dir, &mutations);
        assert_eq!(problems.len(), 3, "{:?}", problems);
        assert!(problems[0].starts_with("no such suite: ") && problems[0].contains("not a suite"));
        assert!(
            problems[1].starts_with("words no test prints: ")
                && problems[1].contains("no test under Tests/")
        );
        assert!(
            problems[2].starts_with("the other suite's test: ")
                && problems[2]
                    .contains("Tests/BetaTests.swift, which the \"alpha\" suite never runs")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
