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

//! Every package under `tools/toolchains` that declares a toolchain is
//! registered in the root `MODULE.bazel` (`register_toolchains`). A toolchain
//! that is declared but not registered is silently unused: toolchain
//! resolution falls back to the rule set's own default, and nothing fails.
//! The Kotlin toolchain lives in its own package (`tools/toolchains/kotlin`)
//! so the presubmit planner can scope a change to it, and that package is
//! registered only once it holds a toolchain, which is the step this guards.
//!
//! "Declares" is read generously, from the BUILD file and every repository
//! .bzl file it loads: any identifier in code that contains `toolchain`
//! (an alias or a plural included), or any loaded symbol named so. What it
//! cannot see is a macro from another repository whose name does not
//! mention `toolchain`; its body is not in this repository to read.

use std::fs;
use std::path::Path;

use crate::Context;

const GROUP: &str = "TOOLCHAINREG";
const TOOLCHAINS: &str = "tools/toolchains";

/// Starlark text with comments removed and every string literal replaced by
/// `"<index>"`, plus the literals' values in order.
fn lex(text: &str) -> (String, Vec<String>) {
    let b = text.as_bytes();
    let mut code = String::with_capacity(text.len());
    let mut lits = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'"' || c == b'\'' {
            let triple = i + 2 < b.len() && b[i + 1] == c && b[i + 2] == c;
            let q = if triple { 3 } else { 1 };
            i += q;
            let start = i;
            let mut end = b.len();
            while i < b.len() {
                if b[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if b[i] == c && (!triple || (i + 2 < b.len() && b[i + 1] == c && b[i + 2] == c)) {
                    end = i;
                    i += q;
                    break;
                }
                if !triple && b[i] == b'\n' {
                    end = i;
                    break;
                }
                i += 1;
            }
            lits.push(text[start..end.max(start)].to_string());
            code.push_str(&format!("\"{}\"", lits.len() - 1));
            continue;
        }
        code.push(c as char);
        i += 1;
    }
    (code, lits)
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The identifiers in lexed code.
fn identifiers(code: &str) -> Vec<&str> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if is_ident(b[i]) {
            let start = i;
            while i < b.len() && is_ident(b[i]) {
                i += 1;
            }
            out.push(&code[start..i]);
        } else {
            i += 1;
        }
    }
    out
}

/// The literal indices inside each call to `name(...)` in lexed code.
/// Whitespace, line breaks included, may sit between the name and `(`.
fn call_literals(code: &str, name: &str) -> Vec<Vec<usize>> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(off) = code[pos..].find(name) {
        let start = pos + off;
        pos = start + name.len();
        if start > 0 && is_ident(b[start - 1]) {
            continue;
        }
        if pos < b.len() && is_ident(b[pos]) {
            continue;
        }
        while pos < b.len() && b[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= b.len() || b[pos] != b'(' {
            continue;
        }
        pos += 1;
        let mut depth = 1;
        let mut end = code.len();
        for (k, ch) in code[pos..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = pos + k;
                        break;
                    }
                }
                _ => {}
            }
        }
        let idx = code[pos..end]
            .split('"')
            .filter_map(|part| part.parse::<usize>().ok())
            .collect();
        out.push(idx);
        pos = end;
    }
    out
}

/// What one BUILD or .bzl file says about toolchains: whether it mentions
/// one itself, and the repository .bzl files it loads (as repo paths).
struct FileScan {
    mentions: bool,
    loads: Vec<String>,
}

/// A `load()` label as a path in this repository, or None for another
/// repository's file. `pkg` is the package of the file doing the loading.
fn load_path(label: &str, pkg: &str) -> Option<String> {
    // `@//` and `@@//` are this repository; `@name//` is another one.
    let l = label.trim_start_matches('@');
    if let Some(rest) = l.strip_prefix(':') {
        return Some(format!("{pkg}/{rest}"));
    }
    let rest = l.strip_prefix("//")?;
    let (p, f) = rest.split_once(':')?;
    Some(if p.is_empty() {
        f.to_string()
    } else {
        format!("{p}/{f}")
    })
}

/// A file mentions a toolchain when its code (not its comments or strings)
/// names an identifier containing `toolchain` (`toolchain`,
/// `define_kt_toolchain`, an alias's target, a plural), or when it loads a
/// symbol whose name contains it (`mk = "define_kt_toolchain"`). Only
/// `toolchain_type` is left out: it declares no toolchain. This is meant to
/// over-match: a false hit asks for a harmless registration, a miss leaves a
/// toolchain silently unused.
fn scan_file(text: &str, pkg: &str) -> FileScan {
    let (code, lits) = lex(text);
    let mut mentions = identifiers(&code)
        .iter()
        .any(|id| id.contains("toolchain") && *id != "toolchain_type");
    let mut loads = Vec::new();
    for call in call_literals(&code, "load") {
        let mut it = call.iter().filter_map(|i| lits.get(*i));
        let Some(file) = it.next() else { continue };
        if it.any(|sym| sym.contains("toolchain") && sym != "toolchain_type") {
            mentions = true;
        }
        if let Some(path) = load_path(file, pkg) {
            loads.push(path);
        }
    }
    FileScan { mentions, loads }
}

/// Whether package `pkg`'s BUILD file declares, or may declare, a toolchain:
/// it mentions one, or a repository .bzl file it loads does, directly or
/// through further loads. A loaded file that cannot be read counts.
fn may_declare(pkg: &str, build: &str, read_bzl: &dyn Fn(&str) -> Option<String>) -> bool {
    let first = scan_file(build, pkg);
    if first.mentions {
        return true;
    }
    let mut seen: Vec<String> = Vec::new();
    let mut todo = first.loads;
    while let Some(path) = todo.pop() {
        if seen.contains(&path) {
            continue;
        }
        seen.push(path.clone());
        let Some(text) = read_bzl(&path) else {
            return true;
        };
        let dir = path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let f = scan_file(&text, dir);
        if f.mentions {
            return true;
        }
        todo.extend(f.loads);
    }
    false
}

/// The labels listed in every `register_toolchains(...)` call.
pub fn registered_patterns(module: &str) -> Vec<String> {
    let (code, lits) = lex(module);
    call_literals(&code, "register_toolchains")
        .into_iter()
        .flatten()
        .filter_map(|i| lits.get(i).cloned())
        .collect()
}

/// Whether a registered pattern covers every toolchain in package `pkg`.
fn covers(pattern: &str, pkg: &str) -> bool {
    let p = pattern.trim_start_matches('@');
    let Some(p) = p.strip_prefix("//") else {
        return false;
    };
    if p == format!("{pkg}:all") || p == format!("{pkg}:*") {
        return true;
    }
    let rec = p.strip_suffix(":all").unwrap_or(p);
    if let Some(base) = rec.strip_suffix("/...") {
        return pkg == base || pkg.starts_with(&format!("{base}/"));
    }
    false
}

/// The packages (as `tools/toolchains/...`) that declare, or may declare, a
/// toolchain but that no `register_toolchains` pattern in `module` covers.
/// `read_bzl` reads a repository .bzl file by its repo path.
pub fn problems(
    module: &str,
    packages: &[(String, String)],
    read_bzl: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    let patterns = registered_patterns(module);
    packages
        .iter()
        .filter(|(pkg, build)| may_declare(pkg, build, read_bzl))
        .filter(|(pkg, _)| !patterns.iter().any(|p| covers(p, pkg)))
        .map(|(pkg, _)| pkg.clone())
        .collect()
}

/// Every package under `tools/toolchains` with its BUILD file's text.
fn toolchain_packages(root: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut stack = vec![TOOLCHAINS.to_string()];
    while let Some(rel) = stack.pop() {
        let dir = format!("{root}/{rel}");
        let rd = fs::read_dir(&dir).map_err(|e| format!("cannot read {rel}: {e}"))?;
        let mut names: Vec<(String, bool)> = rd
            .filter_map(|e| e.ok())
            .map(|e| {
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                (e.file_name().to_string_lossy().into_owned(), is_dir)
            })
            .collect();
        names.sort();
        for (n, is_dir) in names {
            if is_dir {
                stack.push(format!("{rel}/{n}"));
            } else if n == "BUILD" || n == "BUILD.bazel" {
                let text = fs::read_to_string(format!("{dir}/{n}"))
                    .map_err(|e| format!("cannot read {rel}/{n}: {e}"))?;
                out.push((rel.clone(), text));
            }
        }
    }
    out.sort();
    Ok(out)
}

pub fn check_toolchain_registration(ctx: &Context) {
    if !Path::new(&format!("{}/{TOOLCHAINS}", ctx.root)).is_dir() {
        ctx.emit_ok(
            GROUP,
            TOOLCHAINS,
            "absent",
            "absent or registered",
            "no local toolchain packages",
        );
        return;
    }
    let module = match fs::read_to_string(format!("{}/MODULE.bazel", ctx.root)) {
        Ok(m) => m,
        Err(e) => {
            ctx.emit_fail(
                GROUP,
                "MODULE.bazel",
                "unreadable",
                "readable",
                &format!("MODULE.bazel could not be read: {e}"),
                "restore MODULE.bazel",
            );
            return;
        }
    };
    let packages = match toolchain_packages(&ctx.root) {
        Ok(p) => p,
        Err(e) => {
            ctx.emit_fail(
                GROUP,
                TOOLCHAINS,
                "unreadable",
                "readable",
                &e,
                "check permissions under tools/toolchains",
            );
            return;
        }
    };
    let root = ctx.root.clone();
    let read_bzl = move |path: &str| fs::read_to_string(format!("{root}/{path}")).ok();
    let bad = problems(&module, &packages, &read_bzl);
    if bad.is_empty() {
        let declaring = packages
            .iter()
            .filter(|(p, b)| may_declare(p, b, &read_bzl))
            .count();
        ctx.emit_ok(
            GROUP,
            TOOLCHAINS,
            &format!("{declaring} package(s) may declare a toolchain"),
            "every one registered",
            "every toolchain package under tools/toolchains is in register_toolchains",
        );
        return;
    }
    for pkg in bad {
        ctx.emit_fail(
            GROUP,
            &format!("{pkg}/BUILD"),
            "may declare a toolchain, not registered",
            &format!("\"//{pkg}:all\" in register_toolchains"),
            "an unregistered toolchain is silently unused: the rule set's own default applies instead",
            &format!("add \"//{pkg}:all\" to register_toolchains in MODULE.bazel"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkgs(p: &[(&str, &str)]) -> Vec<(String, String)> {
        p.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    const KOTLIN_DOC: &str = "\"\"\"The Kotlin toolchain.\n\nPut define_kt_toolchain here; MODULE.bazel lists it in register_toolchains.\n\"\"\"\n";
    const KOTLIN_TC: &str = "load(\"@rules_kotlin//kotlin:core.bzl\", \"define_kt_toolchain\")\n\ndefine_kt_toolchain(\n    name = \"kotlin_toolchain\",\n    jvm_target = \"11\",\n)\n";

    fn mentions(text: &str) -> bool {
        scan_file(text, "tools/toolchains/kotlin").mentions
    }

    #[test]
    fn a_docstring_or_comment_is_not_a_declaration() {
        assert!(!mentions(KOTLIN_DOC));
        assert!(!mentions("# define_kt_toolchain(name = \"x\")\n"));
        assert!(mentions(KOTLIN_TC));
        assert!(mentions("toolchain (\n    name = \"t\",\n)\n"));
        assert!(!mentions("toolchain_type(name = \"t\")\n"));
        // Loading a toolchain macro is enough: it is there to be called.
        assert!(mentions(
            "load(\"@rules_kotlin//kotlin:core.bzl\", \"define_kt_toolchain\")\n"
        ));
    }

    #[test]
    fn an_unregistered_toolchain_package_fails() {
        let module = "register_toolchains(\"//tools/toolchains:all\")\n";
        let p = pkgs(&[
            ("tools/toolchains", "\"\"\"Shared.\"\"\"\n"),
            (
                "tools/toolchains/kotlin",
                &format!("{KOTLIN_DOC}{KOTLIN_TC}"),
            ),
        ]);
        assert_eq!(
            problems(module, &p, &no_bzl),
            vec!["tools/toolchains/kotlin"]
        );
        // Mentioned only in a comment is not registered.
        let module = "register_toolchains(\n    \"//tools/toolchains:all\",\n    # \"//tools/toolchains/kotlin:all\",\n)\n";
        assert_eq!(
            problems(module, &p, &no_bzl),
            vec!["tools/toolchains/kotlin"]
        );
        // Named outside register_toolchains is not registered either.
        let module = "register_toolchains(\"//tools/toolchains:all\")\nx = \"//tools/toolchains/kotlin:all\"\n";
        assert_eq!(
            problems(module, &p, &no_bzl),
            vec!["tools/toolchains/kotlin"]
        );
    }

    #[test]
    fn a_registered_or_empty_package_passes() {
        let p = pkgs(&[
            ("tools/toolchains", "\"\"\"Shared.\"\"\"\n"),
            (
                "tools/toolchains/kotlin",
                &format!("{KOTLIN_DOC}{KOTLIN_TC}"),
            ),
        ]);
        for module in [
            "register_toolchains(\n    \"//tools/toolchains:all\",\n    \"//tools/toolchains/kotlin:all\",\n)\n",
            "register_toolchains(\"//tools/toolchains/...\")\n",
            "register_toolchains(\"//tools/toolchains/...:all\")\n",
            "register_toolchains(\"//tools/toolchains/kotlin:*\")\n",
            "register_toolchains(\"@//tools/toolchains/kotlin:all\")\n",
        ] {
            assert!(problems(module, &p, &no_bzl).is_empty(), "{module}");
        }
        // A package that declares nothing needs no registration.
        let empty = pkgs(&[("tools/toolchains/kotlin", KOTLIN_DOC)]);
        assert!(problems("", &empty, &no_bzl).is_empty());
    }

    fn no_bzl(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn an_alias_a_renamed_load_or_a_plural_still_counts() {
        for build in [
            // An alias of a toolchain macro, with no load naming it here.
            "_mk = define_kt_toolchain\n_mk(name = \"k\")\n",
            "load(\"@rules_kotlin//kotlin:core.bzl\", mk = \"define_kt_toolchain\")\nmk(name = \"k\")\n",
            "define_kt_toolchains(name = \"k\")\n",
        ] {
            let p = pkgs(&[("tools/toolchains/kotlin", build)]);
            assert_eq!(
                problems("", &p, &no_bzl),
                vec!["tools/toolchains/kotlin"],
                "{build}"
            );
        }
    }

    #[test]
    fn a_macro_in_a_bzl_file_counts() {
        let build = "load(\":defs.bzl\", \"kotlin_setup\")\nkotlin_setup()\n";
        let p = pkgs(&[("tools/toolchains/kotlin", build)]);
        let bzl = |path: &str| -> Option<String> {
            match path {
                "tools/toolchains/kotlin/defs.bzl" => {
                    Some("load(\"//tools/toolchains/kotlin/impl:inner.bzl\", \"inner\")\ndef kotlin_setup():\n    inner()\n".into())
                }
                "tools/toolchains/kotlin/impl/inner.bzl" => Some(
                    "load(\"@rules_kotlin//kotlin:core.bzl\", \"define_kt_toolchain\")\ndef inner():\n    define_kt_toolchain(name = \"k\")\n".into(),
                ),
                _ => None,
            }
        };
        assert_eq!(problems("", &p, &bzl), vec!["tools/toolchains/kotlin"]);
        // A loaded file that cannot be read counts too: it might declare one.
        assert_eq!(problems("", &p, &no_bzl), vec!["tools/toolchains/kotlin"]);
        // A macro file with nothing toolchain-like in it does not.
        let plain = |_: &str| -> Option<String> { Some("def kotlin_setup():\n    pass\n".into()) };
        assert!(problems("", &p, &plain).is_empty());
    }

    #[test]
    fn every_spelling_of_a_load_or_registration_is_read() {
        let bzl = |path: &str| -> Option<String> {
            (path == "tools/toolchains/kotlin/defs.bzl")
                .then(|| "def kotlin_setup():\n    native.toolchain(name = \"k\")\n".to_string())
        };
        for build in [
            // The main repository's canonical label.
            "load(\"@@//tools/toolchains/kotlin:defs.bzl\", \"kotlin_setup\")\nkotlin_setup()\n",
            // Space, or a line break, before the parenthesis.
            "load (\"//tools/toolchains/kotlin:defs.bzl\", \"kotlin_setup\")\nkotlin_setup()\n",
            "load\n(\":defs.bzl\", \"kotlin_setup\")\nkotlin_setup()\n",
        ] {
            let p = pkgs(&[("tools/toolchains/kotlin", build)]);
            assert_eq!(
                problems("", &p, &bzl),
                vec!["tools/toolchains/kotlin"],
                "{build}"
            );
            for module in [
                "register_toolchains (\"//tools/toolchains/kotlin:all\")\n",
                "register_toolchains(\"@@//tools/toolchains/kotlin:all\")\n",
            ] {
                assert!(problems(module, &p, &bzl).is_empty(), "{module}");
            }
        }
    }

    #[test]
    fn the_shared_package_is_checked_too() {
        let p = pkgs(&[("tools/toolchains", KOTLIN_TC)]);
        assert_eq!(problems("", &p, &no_bzl), vec!["tools/toolchains"]);
        assert!(problems(
            "register_toolchains(\"//tools/toolchains:all\")",
            &p,
            &no_bzl
        )
        .is_empty());
    }
}
