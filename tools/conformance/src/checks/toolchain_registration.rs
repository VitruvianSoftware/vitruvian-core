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

/// Whether a BUILD file calls a rule or macro whose name ends in `toolchain`
/// (`toolchain`, `define_kt_toolchain`, `cc_toolchain`, ...). Names in
/// comments, docstrings and `load()` strings do not count.
pub fn declares_toolchain(build: &str) -> bool {
    let (code, _) = lex(build);
    let b = code.as_bytes();
    let needle = b"toolchain";
    let mut pos = 0;
    while let Some(off) = code[pos..].find("toolchain") {
        let at = pos + off;
        let after = at + needle.len();
        pos = after;
        if after < b.len() && is_ident(b[after]) {
            continue;
        }
        let mut j = after;
        while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
            j += 1;
        }
        if j < b.len() && b[j] == b'(' {
            return true;
        }
    }
    false
}

/// The labels listed in every `register_toolchains(...)` call.
pub fn registered_patterns(module: &str) -> Vec<String> {
    let (code, lits) = lex(module);
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(off) = code[pos..].find("register_toolchains(") {
        let start = pos + off;
        if start > 0 && is_ident(code.as_bytes()[start - 1]) {
            pos = start + 1;
            continue;
        }
        let body_start = start + "register_toolchains(".len();
        let mut depth = 1;
        let mut end = code.len();
        for (k, ch) in code[body_start..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = body_start + k;
                        break;
                    }
                }
                _ => {}
            }
        }
        let body = &code[body_start..end];
        for part in body.split('"') {
            if let Ok(idx) = part.parse::<usize>() {
                if let Some(l) = lits.get(idx) {
                    out.push(l.clone());
                }
            }
        }
        pos = end.min(code.len());
        if pos == start {
            break;
        }
    }
    out
}

/// Whether a registered pattern covers every toolchain in package `pkg`.
fn covers(pattern: &str, pkg: &str) -> bool {
    let p = pattern.strip_prefix('@').unwrap_or(pattern);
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

/// The packages (as `tools/toolchains/...`) that declare a toolchain but
/// that no `register_toolchains` pattern in `module` covers.
pub fn problems(module: &str, packages: &[(String, String)]) -> Vec<String> {
    let patterns = registered_patterns(module);
    packages
        .iter()
        .filter(|(_, build)| declares_toolchain(build))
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
    let bad = problems(&module, &packages);
    if bad.is_empty() {
        let declaring = packages
            .iter()
            .filter(|(_, b)| declares_toolchain(b))
            .count();
        ctx.emit_ok(
            GROUP,
            TOOLCHAINS,
            &format!("{declaring} package(s) declare a toolchain"),
            "every one registered",
            "every toolchain package under tools/toolchains is in register_toolchains",
        );
        return;
    }
    for pkg in bad {
        ctx.emit_fail(
            GROUP,
            &format!("{pkg}/BUILD"),
            "declares a toolchain, not registered",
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

    #[test]
    fn a_docstring_or_load_is_not_a_declaration() {
        assert!(!declares_toolchain(KOTLIN_DOC));
        assert!(!declares_toolchain(
            "load(\"@rules_kotlin//kotlin:core.bzl\", \"define_kt_toolchain\")\n# define_kt_toolchain(name = \"x\")\n"
        ));
        assert!(declares_toolchain(KOTLIN_TC));
        assert!(declares_toolchain("toolchain (\n    name = \"t\",\n)\n"));
        assert!(!declares_toolchain("toolchain_type(name = \"t\")\n"));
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
        assert_eq!(problems(module, &p), vec!["tools/toolchains/kotlin"]);
        // Mentioned only in a comment is not registered.
        let module = "register_toolchains(\n    \"//tools/toolchains:all\",\n    # \"//tools/toolchains/kotlin:all\",\n)\n";
        assert_eq!(problems(module, &p), vec!["tools/toolchains/kotlin"]);
        // Named outside register_toolchains is not registered either.
        let module = "register_toolchains(\"//tools/toolchains:all\")\nx = \"//tools/toolchains/kotlin:all\"\n";
        assert_eq!(problems(module, &p), vec!["tools/toolchains/kotlin"]);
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
            assert!(problems(module, &p).is_empty(), "{module}");
        }
        // A package that declares nothing needs no registration.
        let empty = pkgs(&[("tools/toolchains/kotlin", KOTLIN_DOC)]);
        assert!(problems("", &empty).is_empty());
    }

    #[test]
    fn the_shared_package_is_checked_too() {
        let p = pkgs(&[("tools/toolchains", KOTLIN_TC)]);
        assert_eq!(problems("", &p), vec!["tools/toolchains"]);
        assert!(problems("register_toolchains(\"//tools/toolchains:all\")", &p).is_empty());
    }
}
