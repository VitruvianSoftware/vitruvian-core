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

//! `no_prompt_commands`: the terminal commands (`start_process`) the person
//! pre-approved, which run without the Allow dialog. Two ways to match:
//!
//! - [`loose_matches`], the default: the command is one plain command and
//!   starts with an entry's words; every word after them is trusted.
//! - [`matching`], with `strict_commands = true`: also every flag must be
//!   one the entry lists, the program must be a plain name or an absolute
//!   path and not one that runs other code, and it must still be the file
//!   it was when the list was loaded. A flag nobody listed asks first.
//!
//! A command is matched on its words, never on a prefix of its text. It may
//! hold only [`plain_char`]s, none of which starts a second command, a pipe,
//! a redirect, a substitution, a variable, a quote or a wildcard in sh, bash
//! or zsh, so the words split on spaces are exactly the argv the shell runs.

use std::collections::BTreeMap;
use std::fmt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

/// One entry of `no_prompt_commands`: `"gh run view"`, or `{ command = "gh
/// run view", flags = ["--log", "--json"] }` to allow those flags too.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum CommandRule {
    Words(String),
    WithFlags(WithFlags),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WithFlags {
    pub command: String,
    /// Flags allowed anywhere after the command's words, each exactly as
    /// written (`-sb` is its own flag, not `-s` and `-b`); `--json` also
    /// allows `--json=<value>`.
    #[serde(default)]
    pub flags: Vec<String>,
}

impl From<&str> for CommandRule {
    fn from(s: &str) -> CommandRule {
        CommandRule::Words(s.to_string())
    }
}

impl fmt::Display for CommandRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandRule::Words(w) => write!(f, "{w}"),
            CommandRule::WithFlags(w) if w.flags.is_empty() => write!(f, "{}", w.command),
            CommandRule::WithFlags(w) => write!(f, "{} [{}]", w.command, w.flags.join(" ")),
        }
    }
}

/// Programs that run another program, or code, named in their arguments:
/// pre-approving one would pre-approve anything. An entry for one of these
/// (by name or by path) never matches.
pub const RUNNERS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "csh",
    "tcsh",
    "env",
    "sudo",
    "doas",
    "su",
    "xargs",
    "exec",
    "eval",
    "command",
    "builtin",
    "nohup",
    "nice",
    "time",
    "timeout",
    "watch",
    "script",
    "caffeinate",
    "open",
    "osascript",
    "launchctl",
    "python",
    "python3",
    "node",
    "ruby",
    "perl",
    "php",
    "lua",
    "swift",
    "deno",
    "bun",
    "npx",
    "pnpx",
    "bunx",
    "uvx",
];

impl CommandRule {
    /// The words the command must start with.
    pub fn words(&self) -> Vec<&str> {
        match self {
            CommandRule::Words(w) => w.split_whitespace().collect(),
            CommandRule::WithFlags(w) => w.command.split_whitespace().collect(),
        }
    }

    pub fn flags(&self) -> &[String] {
        match self {
            CommandRule::Words(_) => &[],
            CommandRule::WithFlags(w) => &w.flags,
        }
    }

    /// The program the entry names (its first word), if it has one.
    pub fn program(&self) -> Option<&str> {
        self.words().first().copied()
    }

    /// Why this entry can never match a command under `strict_commands`,
    /// or `None` if it can.
    pub fn unusable(&self) -> Option<&'static str> {
        let text = match self {
            CommandRule::Words(w) => w.as_str(),
            CommandRule::WithFlags(w) => w.command.as_str(),
        };
        let words = self.words();
        let Some(program) = words.first() else {
            return Some("it is empty");
        };
        if !text.chars().all(plain_char) {
            return Some("it is not one plain command");
        }
        if let Some(why) = bad_program(program) {
            return Some(why);
        }
        if words.iter().any(|w| w.starts_with('=')) {
            return Some("a word starts with `=`, which zsh expands");
        }
        if RUNNERS.contains(&basename(program)) {
            return Some("that program runs other programs or code");
        }
        if self
            .flags()
            .iter()
            .any(|f| !f.starts_with('-') || f.contains('=') || !f.chars().all(plain_char))
        {
            return Some("a flag must start with `-` and hold no `=` or other special characters");
        }
        None
    }
}

/// Why a command's first word cannot be a pre-approved program: a relative
/// path (`./gh`, `bin/gh`) depends on the working folder, and a `:`
/// (`node:local`) is desktop-commander's own code runner, not a program.
fn bad_program(program: &str) -> Option<&'static str> {
    if program.contains(':') {
        return Some("its program holds a `:`");
    }
    if program.starts_with('~') || program.starts_with('=') || program.starts_with('-') {
        return Some("its program is not a plain name or absolute path");
    }
    if program.contains('/') && !program.starts_with('/') {
        return Some("its program is a relative path");
    }
    None
}

fn basename(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

/// The characters a command may hold and still match. None of them starts
/// a second command, a pipe, a redirect, a substitution, a variable, a
/// quote, a comment, a history expansion or a wildcard in sh, bash or zsh.
/// ASCII only: no look-alike spaces or line separators.
pub fn plain_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            ' ' | '\t' | '/' | '.' | '_' | '-' | ',' | ':' | '=' | '@' | '%' | '+' | '~'
        )
}

/// A `start_process` call's command split into words, if it is one plain
/// command: a `command` string of [`plain_char`]s and no `shell` argument
/// (it picks the program that reads the command). May be empty.
pub fn plain_words(args: &Value) -> Option<Vec<&str>> {
    if args.get("shell").is_some() {
        return None;
    }
    let command = args.get("command").and_then(Value::as_str)?;
    if !command.chars().all(plain_char) {
        return None;
    }
    Some(command.split_whitespace().collect())
}

/// [`plain_words`], for strict matching: also at least one word, and no
/// word starting with `=` (zsh replaces `=ls` with ls's path).
pub fn argv(args: &Value) -> Option<Vec<&str>> {
    let words = plain_words(args)?;
    if words.is_empty() || words.iter().any(|w| w.starts_with('=')) {
        return None;
    }
    Some(words)
}

/// The default matching (`strict_commands = false`), unchanged from
/// before the strict mode: a plain command ([`plain_words`]) whose first
/// words are one entry's words; every word after them is trusted, and an
/// entry's `flags` are not looked at. An empty entry matches nothing.
pub fn loose_matches(rules: &[CommandRule], args: &Value) -> bool {
    let Some(words) = plain_words(args) else {
        return false;
    };
    rules.iter().any(|r| {
        let want = r.words();
        !want.is_empty() && words.len() >= want.len() && words[..want.len()] == want[..]
    })
}

/// Entries the default matching can never use: empty, or holding a
/// character a plain command cannot (a quote, `;`, `*` …).
pub fn loose_unusable(rule: &CommandRule) -> bool {
    let text = match rule {
        CommandRule::Words(w) => w.as_str(),
        CommandRule::WithFlags(w) => w.command.as_str(),
    };
    text.trim().is_empty() || !text.chars().all(plain_char)
}

/// Whether `words` (a command's argv) is what `rule` allows: it starts with
/// the entry's words exactly, and every later word that starts with `-` is
/// one of its flags (`--json=x` for a listed `--json`). Words that are not
/// flags (`123`, `origin/main`) are allowed: they are what a read is about.
fn allows(rule: &CommandRule, words: &[&str]) -> bool {
    if rule.unusable().is_some() {
        return false;
    }
    let want = rule.words();
    if words.len() < want.len() || words[..want.len()] != want[..] {
        return false;
    }
    let flags = rule.flags();
    words[want.len()..].iter().all(|w| {
        !w.starts_with('-') || {
            let name = w.split('=').next().unwrap_or(w);
            flags.iter().any(|f| f == w || f == name)
        }
    })
}

/// What a program was when the list was loaded: the file it resolved to
/// (symlinks followed) and that file's identity, so a file put earlier on
/// `PATH` or written over the program later does not inherit the approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub path: PathBuf,
    dev: u64,
    ino: u64,
    len: u64,
    mtime: (i64, i64),
}

/// Each listed program's [`Pin`], made with the `PATH` desktop-commander's
/// commands get (vrelay's own: desktop-commander inherits it). `None` for a
/// program that did not resolve to a file: its entries never match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pins {
    path_env: Option<String>,
    programs: BTreeMap<String, Option<Pin>>,
}

/// The file `program` runs: itself if absolute, else the first executable
/// of that name on `path_env`.
fn locate(program: &str, path_env: Option<&str>) -> Option<PathBuf> {
    if program.starts_with('/') {
        return Some(PathBuf::from(program));
    }
    crate::bridge::find_on_path(program, path_env)
}

fn identify(p: &Path) -> Option<Pin> {
    let real = std::fs::canonicalize(p).ok()?;
    let m = std::fs::metadata(&real).ok()?;
    if !m.is_file() || m.mode() & 0o111 == 0 {
        return None;
    }
    Some(Pin {
        path: real,
        dev: m.dev(),
        ino: m.ino(),
        len: m.len(),
        mtime: (m.mtime(), m.mtime_nsec()),
    })
}

impl Pins {
    pub fn new(rules: &[CommandRule], path_env: Option<&str>) -> Pins {
        let mut programs = BTreeMap::new();
        for r in rules.iter().filter(|r| r.unusable().is_none()) {
            if let Some(p) = r.program() {
                programs
                    .entry(p.to_string())
                    .or_insert_with(|| locate(p, path_env).and_then(|f| identify(&f)));
            }
        }
        Pins {
            path_env: path_env.map(str::to_string),
            programs,
        }
    }

    /// Whether `program` resolves now, on the same `PATH`, to the same file
    /// it did when pinned.
    fn holds(&self, program: &str) -> bool {
        match self.programs.get(program) {
            Some(Some(pin)) => locate(program, self.path_env.as_deref())
                .and_then(|f| identify(&f))
                .is_some_and(|now| now == *pin),
            _ => false,
        }
    }

    /// One line for vrelay's log: where each listed program resolved.
    pub fn summary(&self) -> String {
        let parts: Vec<String> = self
            .programs
            .iter()
            .map(|(name, pin)| match pin {
                Some(p) => format!("{name} -> {}", p.path.display()),
                None => format!("{name} -> not found (its commands ask first)"),
            })
            .collect();
        parts.join("; ")
    }
}

/// With `strict_commands = true`, the entry that lets this `start_process`
/// call run without asking, if any: the command is one plain command ([`argv`]), an entry allows its
/// words and flags ([`allows`]), and its program is still the file pinned
/// when the list was loaded ([`Pins`]).
pub fn matching<'a>(
    rules: &'a [CommandRule],
    pins: &Pins,
    args: &Value,
) -> Option<&'a CommandRule> {
    let words = argv(args)?;
    if bad_program(words[0]).is_some() {
        return None;
    }
    let rule = rules.iter().find(|r| allows(r, &words))?;
    pins.holds(words[0]).then_some(rule)
}
