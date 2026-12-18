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

//! The tracker's settings read straight from a BUILD file, so the tool runs
//! without Bazel (`track_upstream --from-build //pkg:track_upstream ...`).
//!
//! Under Bazel, `upstream_tracking` in defs.bzl bakes the settings into the
//! binary as `rustc_env`. Here the same `upstream_tracking(...)` call is read
//! from `<pkg>/BUILD` (or `BUILD.bazel`) and the same values are derived the
//! way defs.bzl derives them. Only literal arguments are understood: strings,
//! `+` of strings or lists, lists, dicts, `True`, `False` and `None`. Every
//! `upstream_test` checks the two agree (src/test_main.rs).

use crate::Config;
use std::collections::BTreeMap;
use std::path::Path;

/// The tracker target name when a label names none, and defs.bzl's default.
pub const DEFAULT_TARGET_NAME: &str = "track_upstream";

/// The `rustc_env` keys defs.bzl sets on the tracker binary.
pub const ENV_KEYS: [&str; 10] = [
    "UPSTREAM_TRACK_NAME",
    "UPSTREAM_TRACK_URL",
    "UPSTREAM_TRACK_BRANCH",
    "UPSTREAM_TRACK_LOCAL_DIR",
    "UPSTREAM_TRACK_CHANGES_FILE",
    "UPSTREAM_TRACK_SYNC_DOC",
    "UPSTREAM_TRACK_BAZEL_TARGET",
    "UPSTREAM_TRACK_CACHE_SLUG",
    "UPSTREAM_TRACK_STRIP_MIT_HEADER",
    "UPSTREAM_TRACK_WATCH_HINTS",
];

/// The `upstream_tracking` parameters in declaration order, for positional
/// arguments.
const PARAMS: [&str; 13] = [
    "upstream_name",
    "upstream_url",
    "upstream_branch",
    "name",
    "test_name",
    "local_subdir",
    "changes",
    "sync_doc",
    "strip_mit_header",
    "watch_hints",
    "watch_hint_excludes",
    "required_paths",
    "visibility",
];

/// A Config from the defs.bzl `rustc_env` keys, with main.rs's defaults for
/// any key `lookup` does not know.
pub fn config_from_env<F: Fn(&str) -> Option<String>>(lookup: F) -> Config {
    let get = |k: &str, default: &str| lookup(k).unwrap_or_else(|| default.to_string());
    Config {
        upstream_name: get("UPSTREAM_TRACK_NAME", "upstream"),
        upstream_url: get("UPSTREAM_TRACK_URL", ""),
        upstream_branch: get("UPSTREAM_TRACK_BRANCH", "main"),
        local_dir: get("UPSTREAM_TRACK_LOCAL_DIR", ""),
        changes_file: get("UPSTREAM_TRACK_CHANGES_FILE", "local-changes.tsv"),
        sync_doc: get("UPSTREAM_TRACK_SYNC_DOC", "SYNC.md"),
        bazel_target: get("UPSTREAM_TRACK_BAZEL_TARGET", ":track_upstream"),
        cache_slug: get("UPSTREAM_TRACK_CACHE_SLUG", "default"),
        strip_mit_header: lookup("UPSTREAM_TRACK_STRIP_MIT_HEADER").as_deref() == Some("1"),
        watch_hints: Config::parse_watch_hints(&get("UPSTREAM_TRACK_WATCH_HINTS", "")),
    }
}

/// Splits `//pkg:name` (or `//pkg`, meaning `//pkg:track_upstream`) into the
/// package path and the target name.
pub fn parse_label(label: &str) -> Result<(String, String), String> {
    let rest = label
        .strip_prefix("@//")
        .or_else(|| label.strip_prefix("//"))
        .ok_or_else(|| format!("{label:?}: want an absolute label such as //pkg:track_upstream"))?;
    let (pkg, name) = match rest.split_once(':') {
        Some((p, n)) => (p, n),
        None => (rest, DEFAULT_TARGET_NAME),
    };
    if name.is_empty() || name.contains(':') || pkg.starts_with('/') || pkg.ends_with('/') {
        return Err(format!("{label:?} is not a valid //pkg:name label"));
    }
    if pkg.split('/').any(|c| c == ".." || c == ".") {
        return Err(format!("{label:?}: package path must not contain . or .."));
    }
    Ok((pkg.to_string(), name.to_string()))
}

/// The Config defs.bzl compiles into `target`, read from the BUILD file under
/// `repo_root`.
pub fn config_from_build(repo_root: &Path, target: &str) -> Result<Config, String> {
    let (pkg, name) = parse_label(target)?;
    let dir = repo_root.join(&pkg);
    let path = ["BUILD", "BUILD.bazel"]
        .iter()
        .map(|f| dir.join(f))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("{target}: no BUILD or BUILD.bazel in {}", dir.display()))?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    config_from_build_text(&pkg, &name, &text).map_err(|e| format!("{}: {e}", path.display()))
}

/// [`config_from_build`] on BUILD text already read, for package `pkg`.
pub fn config_from_build_text(pkg: &str, name: &str, text: &str) -> Result<Config, String> {
    let calls = upstream_tracking_calls(text)?;
    let mut found = Vec::new();
    for args in &calls {
        let call_name = opt_str(args, "name")?.unwrap_or_else(|| DEFAULT_TARGET_NAME.into());
        if call_name == name {
            return derive(pkg, args);
        }
        found.push(call_name);
    }
    Err(format!(
        "no upstream_tracking(name = {name:?}) call (found: {})",
        if found.is_empty() {
            "none".to_string()
        } else {
            found.join(", ")
        }
    ))
}

/// What defs.bzl's `upstream_tracking` computes from its arguments.
fn derive(pkg: &str, args: &BTreeMap<String, Value>) -> Result<Config, String> {
    let req = |k: &str| opt_str(args, k)?.ok_or_else(|| format!("upstream_tracking needs {k}"));
    let upstream_name = req("upstream_name")?;
    let upstream_url = req("upstream_url")?;
    let dflt = |k: &str, d: &str| Ok::<_, String>(opt_str(args, k)?.unwrap_or_else(|| d.into()));
    let upstream_branch = dflt("upstream_branch", "main")?;
    let name = dflt("name", DEFAULT_TARGET_NAME)?;
    let local_subdir = dflt("local_subdir", "upstream")?;
    let changes = dflt("changes", "local-changes.tsv")?;
    let sync_doc = dflt("sync_doc", "SYNC.md")?;
    let strip_mit_header = match args.get("strip_mit_header") {
        None | Some(Value::None) => false,
        Some(Value::Bool(b)) => *b,
        Some(v) => return Err(format!("strip_mit_header: want True or False, got {v:?}")),
    };

    let join = |f: &str| {
        if pkg.is_empty() {
            f.to_string()
        } else {
            format!("{pkg}/{f}")
        }
    };
    let clean_subdir = local_subdir.trim_matches('/');
    let local_dir = if clean_subdir.is_empty() {
        pkg.to_string()
    } else {
        join(clean_subdir)
    };
    let mut cache_slug = if pkg.is_empty() {
        upstream_name.to_lowercase().replace(' ', "-")
    } else {
        pkg.replace('/', "-")
    };
    if name != DEFAULT_TARGET_NAME {
        cache_slug = format!("{cache_slug}-{name}");
    }

    let hints = string_dict(args, "watch_hints")?;
    let excludes = list_dict(args, "watch_hint_excludes")?;
    Ok(Config {
        upstream_name,
        upstream_url,
        upstream_branch,
        local_dir,
        changes_file: join(&changes),
        sync_doc: join(&sync_doc),
        bazel_target: format!("//{pkg}:{name}"),
        cache_slug,
        strip_mit_header,
        watch_hints: Config::parse_watch_hints(&encode_watch_hints(&hints, &excludes)?),
    })
}

/// defs.bzl's `_encode_watch_hints`, with its checks and messages.
fn encode_watch_hints(
    hints: &BTreeMap<String, String>,
    excludes: &BTreeMap<String, Vec<String>>,
) -> Result<String, String> {
    let bad = |s: &str| s.contains('\t') || s.contains('\n');
    let mut lines = Vec::new();
    for (prefix, msg) in hints {
        if bad(prefix) {
            return Err(format!(
                "upstream_tracking: watch_hints key must not contain tabs or newlines: {prefix:?}"
            ));
        }
        if bad(msg) {
            return Err(format!(
                "upstream_tracking: watch_hints message must not contain tabs or newlines: {msg:?}"
            ));
        }
        let ex = excludes.get(prefix).cloned().unwrap_or_default();
        if let Some(e) = ex.iter().find(|e| bad(e) || e.contains(',')) {
            return Err(format!("upstream_tracking: watch_hint_excludes entry must not contain tabs, newlines, or commas: {e:?}"));
        }
        lines.push(format!("{prefix}\t{}\t{msg}", ex.join(",")));
    }
    Ok(lines.join("\n"))
}

// --- values -------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Str(String),
    Bool(bool),
    None,
    List(Vec<Value>),
    Dict(Vec<(Value, Value)>),
    /// Anything that is not a literal (a variable, a call, arithmetic): kept
    /// as its source text so an argument the tracker ignores does not fail.
    Opaque(String),
}

fn opt_str(args: &BTreeMap<String, Value>, k: &str) -> Result<Option<String>, String> {
    match args.get(k) {
        None => Ok(None),
        Some(Value::Str(s)) => Ok(Some(s.clone())),
        Some(v) => Err(format!("{k}: want a string literal, got {v:?}")),
    }
}

fn dict_entries<'a>(
    args: &'a BTreeMap<String, Value>,
    k: &str,
) -> Result<&'a [(Value, Value)], String> {
    match args.get(k) {
        None => Ok(&[]),
        Some(Value::Dict(d)) => Ok(d),
        Some(v) => Err(format!("{k}: want a dict literal, got {v:?}")),
    }
}

fn string_dict(
    args: &BTreeMap<String, Value>,
    k: &str,
) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for (key, val) in dict_entries(args, k)? {
        match (key, val) {
            (Value::Str(a), Value::Str(b)) => insert_once(&mut out, k, a, b.clone())?,
            _ => {
                return Err(format!(
                    "{k}: want string keys and values, got {key:?}: {val:?}"
                ))
            }
        }
    }
    Ok(out)
}

fn list_dict(
    args: &BTreeMap<String, Value>,
    k: &str,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut out = BTreeMap::new();
    for (key, val) in dict_entries(args, k)? {
        let items = match (key, val) {
            (Value::Str(_), Value::List(items)) => items,
            _ => {
                return Err(format!(
                    "{k}: want string keys and list values, got {key:?}: {val:?}"
                ))
            }
        };
        let strs = items
            .iter()
            .map(|v| match v {
                Value::Str(s) => Ok(s.clone()),
                other => Err(format!("{k}: want strings in each list, got {other:?}")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        if let Value::Str(a) = key {
            insert_once(&mut out, k, a, strs)?;
        }
    }
    Ok(out)
}

/// Starlark rejects a dict literal that repeats a key; so does this.
fn insert_once<V>(out: &mut BTreeMap<String, V>, k: &str, key: &str, v: V) -> Result<(), String> {
    if out.insert(key.to_string(), v).is_some() {
        return Err(format!("{k}: duplicate key {key:?}"));
    }
    Ok(())
}

// --- tokens -------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Punct(char),
}

fn lex(text: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == '\\' {
            i += 1;
        } else if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c.is_alphanumeric() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let raw = matches!(word.as_str(), "r" | "R");
            if (raw || matches!(word.as_str(), "b" | "rb" | "br"))
                && matches!(chars.get(i), Some('"' | '\''))
            {
                let (s, next) = lex_string(&chars, i, raw || word.contains('r'))?;
                toks.push(Tok::Str(s));
                i = next;
            } else {
                toks.push(Tok::Ident(word));
            }
        } else if c == '"' || c == '\'' {
            let (s, next) = lex_string(&chars, i, false)?;
            toks.push(Tok::Str(s));
            i = next;
        } else {
            toks.push(Tok::Punct(c));
            i += 1;
        }
    }
    Ok(toks)
}

/// One string literal starting at `chars[start]` (its opening quote).
fn lex_string(chars: &[char], start: usize, raw: bool) -> Result<(String, usize), String> {
    let q = chars[start];
    let triple = chars.get(start + 1) == Some(&q) && chars.get(start + 2) == Some(&q);
    let mut i = start + if triple { 3 } else { 1 };
    let mut out = String::new();
    loop {
        let Some(&c) = chars.get(i) else {
            return Err("unterminated string literal".into());
        };
        if c == q && (!triple || (chars.get(i + 1) == Some(&q) && chars.get(i + 2) == Some(&q))) {
            return Ok((out, i + if triple { 3 } else { 1 }));
        }
        if c == '\n' && !triple {
            return Err("newline in a single-quoted string literal".into());
        }
        if c == '\\' && !raw {
            let Some(&e) = chars.get(i + 1) else {
                return Err("unterminated string literal".into());
            };
            match e {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '0' => out.push('\0'),
                '\n' => {}
                '\\' | '"' | '\'' => out.push(e),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
            i += 2;
            continue;
        }
        if c == '\\' && raw && chars.get(i + 1).is_some() {
            out.push(c);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
}

// --- calls --------------------------------------------------------------------

/// The keyword arguments of every top-level `upstream_tracking(...)` call.
fn upstream_tracking_calls(text: &str) -> Result<Vec<BTreeMap<String, Value>>, String> {
    let toks = lex(text)?;
    let mut calls = Vec::new();
    let mut depth = 0i32;
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            Tok::Punct('(' | '[' | '{') => depth += 1,
            Tok::Punct(')' | ']' | '}') => depth -= 1,
            Tok::Ident(w)
                if depth == 0
                    && w == "upstream_tracking"
                    && toks.get(i + 1) == Some(&Tok::Punct('('))
                    && !follows_dot_or_def(&toks, i) =>
            {
                let mut p = Parser {
                    toks: &toks,
                    i: i + 2,
                };
                calls.push(p.call_args()?);
                i = p.i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    Ok(calls)
}

/// Whether `toks[i]` is a method (`x.upstream_tracking`) or a definition
/// (`def upstream_tracking`) rather than a call of the macro.
fn follows_dot_or_def(toks: &[Tok], i: usize) -> bool {
    match i.checked_sub(1).map(|p| &toks[p]) {
        Some(Tok::Punct('.')) => true,
        Some(Tok::Ident(w)) => w == "def",
        _ => false,
    }
}

struct Parser<'a> {
    toks: &'a [Tok],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.i)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Punct(c)) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    /// The arguments after `upstream_tracking(`, through its `)`.
    fn call_args(&mut self) -> Result<BTreeMap<String, Value>, String> {
        let mut args = BTreeMap::new();
        let mut positional = 0;
        while !self.eat(')') {
            let key = match (self.peek(), self.toks.get(self.i + 1)) {
                (Some(Tok::Ident(k)), Some(Tok::Punct('=')))
                    if self.toks.get(self.i + 2) != Some(&Tok::Punct('=')) =>
                {
                    let k = k.clone();
                    self.i += 2;
                    k
                }
                _ => {
                    let k = PARAMS
                        .get(positional)
                        .ok_or("upstream_tracking: too many positional arguments")?;
                    positional += 1;
                    (*k).to_string()
                }
            };
            let v = self.expr()?;
            if args.insert(key.clone(), v).is_some() {
                return Err(format!("upstream_tracking: {key} given twice"));
            }
            if !self.eat(',') && self.peek() != Some(&Tok::Punct(')')) {
                return Err(format!(
                    "upstream_tracking: expected , or ) after {key}, got {:?}",
                    self.peek()
                ));
            }
        }
        Ok(args)
    }

    /// `atom (+ atom)*`, folding `+` of two strings or two lists.
    fn expr(&mut self) -> Result<Value, String> {
        let start = self.i;
        let mut v = self.atom()?;
        while self.eat('+') {
            let rhs = self.atom()?;
            v = match (v, rhs) {
                (Value::Str(a), Value::Str(b)) => Value::Str(a + &b),
                (Value::List(mut a), Value::List(b)) => {
                    a.extend(b);
                    Value::List(a)
                }
                _ => Value::Opaque(String::new()),
            };
        }
        // Anything else up to the end of the argument makes it opaque.
        if !matches!(
            self.peek(),
            Some(Tok::Punct(',' | ')' | ']' | '}' | ':')) | None
        ) {
            self.skip_rest();
            v = Value::Opaque(String::new());
        }
        if let Value::Opaque(_) = v {
            v = Value::Opaque(format!("{:?}", &self.toks[start..self.i]));
        }
        Ok(v)
    }

    fn atom(&mut self) -> Result<Value, String> {
        let Some(t) = self.peek().cloned() else {
            return Err("upstream_tracking: unexpected end of file".into());
        };
        self.i += 1;
        Ok(match t {
            Tok::Str(s) => Value::Str(s),
            Tok::Ident(w) if w == "True" => Value::Bool(true),
            Tok::Ident(w) if w == "False" => Value::Bool(false),
            Tok::Ident(w) if w == "None" => Value::None,
            Tok::Punct('[') => Value::List(self.items(']', |p| p.expr())?),
            Tok::Punct('{') => Value::Dict(self.items('}', |p| {
                let k = p.expr()?;
                if !p.eat(':') {
                    return Err(format!(
                        "upstream_tracking: expected : in a dict, got {:?}",
                        p.peek()
                    ));
                }
                Ok((k, p.expr()?))
            })?),
            _ => {
                self.i -= 1;
                self.skip_rest();
                Value::Opaque(String::new())
            }
        })
    }

    /// Comma-separated `item`s through the closing `close`.
    fn items<T>(
        &mut self,
        close: char,
        item: impl Fn(&mut Self) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let mut out = Vec::new();
        while !self.eat(close) {
            out.push(item(self)?);
            if !self.eat(',') && self.peek() != Some(&Tok::Punct(close)) {
                return Err(format!(
                    "upstream_tracking: expected , or {close}, got {:?}",
                    self.peek()
                ));
            }
        }
        Ok(out)
    }

    /// Skips to the `,` or closing bracket that ends the current argument.
    fn skip_rest(&mut self) {
        let mut depth = 0i32;
        while let Some(t) = self.peek() {
            match t {
                Tok::Punct('(' | '[' | '{') => depth += 1,
                Tok::Punct(')' | ']' | '}') if depth == 0 => return,
                Tok::Punct(')' | ']' | '}') => depth -= 1,
                Tok::Punct(',' | ':') if depth == 0 => return,
                _ => {}
            }
            self.i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WatchHint;

    fn hint(prefix: &str, ex: &[&str], message: &str) -> WatchHint {
        WatchHint {
            prefix: prefix.into(),
            exclude_prefixes: ex.iter().map(|s| s.to_string()).collect(),
            message: message.into(),
        }
    }

    #[test]
    fn labels() {
        assert_eq!(parse_label("//a/b:c").unwrap(), ("a/b".into(), "c".into()));
        assert_eq!(
            parse_label("@//a/b").unwrap(),
            ("a/b".into(), "track_upstream".into())
        );
        for bad in [":c", "a/b:c", "//a/b:", "//a/../b:c", "//a/b/:c", "//a:b:c"] {
            assert!(parse_label(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn defaults_follow_defs_bzl() {
        let text = r#"
load("//packages/upstream-track:defs.bzl", "upstream_tracking")
# upstream_tracking(name = "commented_out")
upstream_tracking(
    upstream_name = "Some Thing",
    upstream_url = "https://example.invalid/x",
)
"#;
        let c = config_from_build_text("apps/x", "track_upstream", text).unwrap();
        assert_eq!(c.upstream_name, "Some Thing");
        assert_eq!(c.upstream_branch, "main");
        assert_eq!(c.local_dir, "apps/x/upstream");
        assert_eq!(c.changes_file, "apps/x/local-changes.tsv");
        assert_eq!(c.sync_doc, "apps/x/SYNC.md");
        assert_eq!(c.bazel_target, "//apps/x:track_upstream");
        assert_eq!(c.cache_slug, "apps-x");
        assert!(!c.strip_mit_header);
        assert!(c.watch_hints.is_empty());
        // The root package: the cache slug comes from the upstream's name.
        let c = config_from_build_text("", "track_upstream", text).unwrap();
        assert_eq!(c.cache_slug, "some-thing");
        assert_eq!(c.local_dir, "upstream");
        assert_eq!(c.changes_file, "local-changes.tsv");
    }

    #[test]
    fn picks_the_named_call_and_derives_its_slug() {
        let text = r#"
upstream_tracking(
    name = "track_a",
    changes = "a.tsv",
    local_subdir = "/up-a/",
    upstream_branch = "master",
    upstream_name = "A",
    upstream_url = "https://example.invalid/" + "a",
    strip_mit_header = True,
    visibility = SOME_VISIBILITY + ["//x:y"],
    required_paths = [p for p in PATHS],
)
upstream_tracking("B", 'https://example.invalid/b', local_subdir = "")
"#;
        let a = config_from_build_text("apps/k", "track_a", text).unwrap();
        assert_eq!(a.upstream_url, "https://example.invalid/a");
        assert_eq!(a.local_dir, "apps/k/up-a");
        assert_eq!(a.changes_file, "apps/k/a.tsv");
        assert_eq!(a.cache_slug, "apps-k-track_a");
        assert_eq!(a.upstream_branch, "master");
        assert!(a.strip_mit_header);
        let b = config_from_build_text("apps/k", "track_upstream", text).unwrap();
        assert_eq!(
            (b.upstream_name.as_str(), b.local_dir.as_str()),
            ("B", "apps/k")
        );
        let err = config_from_build_text("apps/k", "nope", text).unwrap_err();
        assert!(err.contains("track_a, track_upstream"), "{err}");
    }

    #[test]
    fn watch_hints_sort_escape_and_exclude() {
        let text = r#"upstream_tracking(
    upstream_name = "N",
    upstream_url = "u",
    watch_hints = {
        "web/": "Rebuild \"dist\" (see `x`).",
        "Cargo.toml": 'bump {a,b}: # not a comment',
    },
    watch_hint_excludes = {"web/": ["web/docs/", "web/README.md"]},
)"#;
        let c = config_from_build_text("p", "track_upstream", text).unwrap();
        assert_eq!(
            c.watch_hints,
            vec![
                hint("Cargo.toml", &[], "bump {a,b}: # not a comment"),
                hint(
                    "web/",
                    &["web/docs/", "web/README.md"],
                    "Rebuild \"dist\" (see `x`)."
                ),
            ]
        );
    }

    #[test]
    fn rejects_what_defs_bzl_rejects() {
        let cases = [
            (
                r#"upstream_tracking(upstream_url = "u")"#,
                "needs upstream_name",
            ),
            (
                r#"upstream_tracking(upstream_name = N, upstream_url = "u")"#,
                "string literal",
            ),
            (
                r#"upstream_tracking(upstream_name = "n", upstream_url = "u", watch_hints = {"a\tb": "m"})"#,
                "tabs or newlines",
            ),
            (
                r#"upstream_tracking(upstream_name = "n", upstream_url = "u", watch_hints = {"a": "m"}, watch_hint_excludes = {"a": ["x,y"]})"#,
                "commas",
            ),
            (
                r#"upstream_tracking(upstream_name = "n", upstream_url = "u", watch_hints = {"a": "m", "a": "n"})"#,
                "duplicate key",
            ),
            (
                r#"upstream_tracking(upstream_name = "n", upstream_name = "u")"#,
                "given twice",
            ),
            (
                r#"upstream_tracking(upstream_name = "n", upstream_url = "u", strip_mit_header = "yes")"#,
                "True or False",
            ),
            ("upstream_tracking(upstream_name = \"n", "unterminated"),
        ];
        for (text, want) in cases {
            let err = config_from_build_text("p", "track_upstream", text).unwrap_err();
            assert!(err.contains(want), "{text}: {err}");
        }
    }

    #[test]
    fn docstrings_and_other_calls_are_skipped() {
        let text = "\"\"\"Doc with upstream_tracking( inside.\"\"\"\n\
            x.upstream_tracking(name = \"method\")\n\
            def upstream_tracking(name = \"def\"): pass\n\
            rust_library(name = \"lib\", srcs = [\"upstream_tracking(\"])\n\
            upstream_tracking(upstream_name = r\"raw\\d\", upstream_url = \"u\")\n";
        let c = config_from_build_text("p", "track_upstream", text).unwrap();
        assert_eq!(c.upstream_name, "raw\\d");
    }

    #[test]
    fn env_lookup_defaults_match_main() {
        let c = config_from_env(|_| None);
        assert_eq!(c.upstream_name, "upstream");
        assert_eq!(c.bazel_target, ":track_upstream");
        assert!(!c.strip_mit_header);
        let c = config_from_env(|k| (k == "UPSTREAM_TRACK_STRIP_MIT_HEADER").then(|| "1".into()));
        assert!(c.strip_mit_header);
    }

    /// This package's own declaration, read from the BUILD next to the tests
    /// (Bazel runs them from the runfiles root, plain rustc from the repo root).
    #[test]
    fn sample_declaration() {
        let c = config_from_build(
            Path::new("."),
            "//packages/upstream-track:sample_track_upstream",
        )
        .unwrap();
        assert_eq!(c.upstream_name, "SampleUpstream");
        assert_eq!(
            c.local_dir,
            "packages/upstream-track/testdata/sample-upstream"
        );
        assert_eq!(
            c.changes_file,
            "packages/upstream-track/testdata/sample-local-changes.tsv"
        );
        assert_eq!(
            c.cache_slug,
            "packages-upstream-track-sample_track_upstream"
        );
        assert_eq!(
            c.watch_hints,
            vec![hint("web/", &[], "Rebuild upstream/web/dist/")]
        );
    }
}
