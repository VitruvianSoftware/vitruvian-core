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

//! The `:version_test` checks every Vitruvian Atrium extension runs.
//!
//! Holds `vitruvian-tool.json` to `release-please`'s JSON layout (every
//! non-empty array one item a line, 2-space indent, trailing newline) and
//! verifies its version stays in lockstep with `release-please-config.json`,
//! `.release-please-manifest.json`, and any source files that also carry the
//! version (see [`VersionLine`]).

use std::fs;
use std::path::PathBuf;

use vitruvian_pycompat::json::{self, Value};

/// A source file that carries the version on a `x-release-please-version` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionLine {
    /// Environment variable holding the file's runfiles path.
    pub path_env: &'static str,
    /// Name used in the problem text, e.g. `Version.swift`.
    pub label: &'static str,
    /// The exact line, with `{version}` standing for the version.
    pub template: &'static str,
}

impl VersionLine {
    /// The line the file must contain for `version`.
    pub fn expected(&self, version: &str) -> String {
        self.template.replace("{version}", version)
    }
}

/// What one extension's version lockstep looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lockstep {
    /// `vitruvian-tool.json`'s path relative to the release-please package,
    /// as its `extra-files` entry names it.
    pub manifest_path_in_package: &'static str,
    /// Source files that must carry the same version.
    pub version_lines: &'static [VersionLine],
}

impl Lockstep {
    /// The common case: the manifest sits at the package root and no source
    /// file carries the version.
    pub const DEFAULT: Lockstep = Lockstep {
        manifest_path_in_package: "vitruvian-tool.json",
        version_lines: &[],
    };
}

/// `X.Y.Z` with three unsigned integers, or `None`.
pub fn semver(text: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    Some((
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    ))
}

fn format_value(val: &Value, indent: usize) -> String {
    match val {
        Value::Null => "null".to_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Value::Int(s) => s.clone(),
        Value::Float(_) => json::dumps(val),
        Value::Str(s) => json::quote(s, false),
        Value::Arr(items) => {
            if items.is_empty() {
                return "[]".to_string();
            }
            let inner_pad = " ".repeat(indent + 2);
            let outer_pad = " ".repeat(indent);
            let parts: Vec<String> = items
                .iter()
                .map(|item| format!("{inner_pad}{}", format_value(item, indent + 2)))
                .collect();
            format!("[\n{}\n{outer_pad}]", parts.join(",\n"))
        }
        Value::Obj(entries) => {
            if entries.is_empty() {
                return "{}".to_string();
            }
            let inner_pad = " ".repeat(indent + 2);
            let outer_pad = " ".repeat(indent);
            let parts: Vec<String> = entries
                .iter()
                .map(|(k, v)| {
                    format!(
                        "{inner_pad}{}: {}",
                        json::quote(k, false),
                        format_value(v, indent + 2)
                    )
                })
                .collect();
            format!("{{\n{}\n{outer_pad}}}", parts.join(",\n"))
        }
    }
}

/// `text` rewritten the way release-please writes JSON back.
pub fn release_please_layout(text: &str) -> Result<String, String> {
    let val = json::loads(text).map_err(|e| e.python_str())?;
    let mut out = format_value(&val, 0);
    out.push('\n');
    Ok(out)
}

fn parse(label: &str, text: &str) -> Result<Value, String> {
    json::loads(text).map_err(|e| format!("cannot parse {label}: {}", e.python_str()))
}

fn first_value(v: &Value) -> Option<&Value> {
    v.as_obj()
        .and_then(|entries| entries.first())
        .map(|(_, v)| v)
}

/// Every lockstep problem, in the order a reader should fix them.
///
/// `version_line_texts` holds the contents of each of `spec.version_lines`,
/// in the same order. `Err` means a file is not JSON at all.
pub fn problems(
    spec: &Lockstep,
    manifest_text: &str,
    rp_manifest_text: &str,
    rp_config_text: &str,
    version_line_texts: &[String],
) -> Result<Vec<String>, String> {
    let mut problems = Vec::new();

    let layout = release_please_layout(manifest_text)
        .map_err(|e| format!("vitruvian-tool.json is not valid JSON: {e}"))?;
    if manifest_text != layout {
        problems.push(
            "vitruvian-tool.json is not in the layout release-please writes \
             (every array one item a line); the release PR would fail tidy-check"
                .to_string(),
        );
    }

    let manifest = parse("vitruvian-tool.json", manifest_text)?;
    let manifest_version = manifest
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    if semver(&manifest_version).is_none() {
        problems.push(format!(
            "vitruvian-tool.json's version {manifest_version:?} is not X.Y.Z"
        ));
    }

    for (line, text) in spec.version_lines.iter().zip(version_line_texts) {
        if !text.contains(&line.expected(&manifest_version)) {
            problems.push(format!(
                "{} does not match vitruvian-tool.json version {manifest_version}",
                line.label
            ));
        }
    }

    let rp_manifest = parse(".release-please-manifest.json", rp_manifest_text)?;
    let released = first_value(&rp_manifest)
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let config = parse("release-please-config.json", rp_config_text)?;
    let package = config
        .get("packages")
        .and_then(first_value)
        .ok_or_else(|| "no package in release-please-config.json".to_string())?;

    let expected = if released == "0.0.0" {
        package
            .get("initial-version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    } else {
        released.to_string()
    };
    if expected != manifest_version {
        problems.push(format!(
            "release-please says the version is {expected}, \
             vitruvian-tool.json says {manifest_version}"
        ));
    }

    let has_manifest_updater = package
        .get("extra-files")
        .and_then(|e| e.as_arr())
        .map(|arr| {
            arr.iter().any(|entry| {
                entry.get("type").and_then(|t| t.as_str()) == Some("json")
                    && entry.get("path").and_then(|p| p.as_str())
                        == Some(spec.manifest_path_in_package)
                    && entry.get("jsonpath").and_then(|j| j.as_str()) == Some("$.version")
            })
        })
        .unwrap_or(false);
    if !has_manifest_updater {
        problems.push(format!(
            "release-please-config.json does not update $.version in {}",
            spec.manifest_path_in_package
        ));
    }

    Ok(problems)
}

/// Looks up one environment variable by name. [`assert_lockstep_from_env`]
/// passes the real process environment; tests pass their own values, because
/// Rust runs a crate's tests as threads of one process and setting a real
/// variable would change it for every other test running at the same time.
pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

fn env_path(var: &str, env: EnvLookup) -> PathBuf {
    PathBuf::from(env(var).unwrap_or_else(|| panic!("{var} must be set")))
}

fn read(var: &str, env: EnvLookup) -> String {
    let path = env_path(var, env);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// The whole `:version_test`: reads `MANIFEST_PATH`, `RP_MANIFEST_PATH`,
/// `RP_CONFIG_PATH` and each [`VersionLine::path_env`], prints every problem,
/// and panics if there is any.
pub fn assert_lockstep_from_env(spec: &Lockstep) {
    assert_lockstep_with_env(spec, &|key| std::env::var(key).ok())
}

/// [`assert_lockstep_from_env`], reading the paths through `env` instead of
/// the process environment.
pub fn assert_lockstep_with_env(spec: &Lockstep, env: EnvLookup) {
    let manifest = read("MANIFEST_PATH", env);
    let rp_manifest = read("RP_MANIFEST_PATH", env);
    let rp_config = read("RP_CONFIG_PATH", env);
    let lines: Vec<String> = spec
        .version_lines
        .iter()
        .map(|l| read(l.path_env, env))
        .collect();
    let problems = problems(spec, &manifest, &rp_manifest, &rp_config, &lines)
        .unwrap_or_else(|e| panic!("{e}"));
    if !problems.is_empty() {
        for p in &problems {
            eprintln!("{p}");
        }
        panic!("{} version problem(s)", problems.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::scratch_dir;

    const MANIFEST: &str = "{\n  \"version\": \"0.1.2\",\n  \"uses\": [\n    \"notify\"\n  ]\n}\n";
    const RP_MANIFEST: &str = "{\n  \"apps/x\": \"0.1.2\"\n}\n";
    const RP_CONFIG: &str = r#"{"packages": {"apps/x": {"extra-files": [
        {"type": "json", "path": "vitruvian-tool.json", "jsonpath": "$.version"}]}}}"#;

    const SWIFT: VersionLine = VersionLine {
        path_env: "VERSION_SWIFT_PATH",
        label: "Version.swift",
        template: "public static let current = \"{version}\" // x-release-please-version",
    };
    const WITH_SWIFT: Lockstep = Lockstep {
        manifest_path_in_package: "vitruvian-tool.json",
        version_lines: &[SWIFT],
    };

    fn check(
        spec: &Lockstep,
        manifest: &str,
        rp: &str,
        config: &str,
        lines: &[&str],
    ) -> Vec<String> {
        let lines: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        problems(spec, manifest, rp, config, &lines).unwrap()
    }

    #[test]
    fn release_please_layout_expands_short_arrays() {
        let collapsed = "{\n  \"version\": \"0.1.0\",\n  \"uses\": [\"notify\", \"storage\"]\n}\n";
        let expanded =
            "{\n  \"version\": \"0.1.0\",\n  \"uses\": [\n    \"notify\",\n    \"storage\"\n  ]\n}\n";
        assert_eq!(release_please_layout(collapsed).unwrap(), expanded);
        assert_eq!(release_please_layout(expanded).unwrap(), expanded);
    }

    #[test]
    fn release_please_layout_scalars_and_empties() {
        let text = "{\"a\": null, \"b\": true, \"c\": false, \"d\": -12, \"e\": 1.5, \"f\": [], \"g\": {}, \"h\": [{\"i\": 1}]}";
        let want = "{\n  \"a\": null,\n  \"b\": true,\n  \"c\": false,\n  \"d\": -12,\n  \"e\": 1.5,\n  \"f\": [],\n  \"g\": {},\n  \"h\": [\n    {\n      \"i\": 1\n    }\n  ]\n}\n";
        assert_eq!(release_please_layout(text).unwrap(), want);
    }

    #[test]
    fn release_please_layout_escapes_like_json_stringify() {
        // Quotes, backslashes and control characters are escaped; non-ASCII
        // and '/' are written as they are (what serde_json and JSON.stringify
        // write).
        let bs = '\u{5c}';
        let text = format!("{{\"k\": \"a{bs}\"b{bs}{bs}c{bs}nd{bs}u0001 \u{e9} /\"}}");
        let want = format!("{{\n  \"k\": \"a{bs}\"b{bs}{bs}c{bs}nd{bs}u0001 \u{e9} /\"\n}}\n");
        assert_eq!(release_please_layout(&text).unwrap(), want);
    }

    #[test]
    fn release_please_layout_keeps_key_order() {
        let text = "{\"z\": 1, \"a\": 2}";
        assert_eq!(
            release_please_layout(text).unwrap(),
            "{\n  \"z\": 1,\n  \"a\": 2\n}\n"
        );
    }

    #[test]
    fn release_please_layout_rejects_invalid_json() {
        assert!(release_please_layout("{").is_err());
    }

    #[test]
    fn semver_validation() {
        assert_eq!(semver("0.1.0"), Some((0, 1, 0)));
        assert_eq!(semver("10.20.30"), Some((10, 20, 30)));
        assert_eq!(semver("1.2"), None);
        assert_eq!(semver("1.2.x"), None);
        assert_eq!(semver("1.2.3.4"), None);
        assert_eq!(semver(""), None);
        assert_eq!(semver("-1.2.3"), None);
    }

    #[test]
    fn version_line_expected() {
        assert_eq!(
            SWIFT.expected("1.2.3"),
            "public static let current = \"1.2.3\" // x-release-please-version"
        );
    }

    #[test]
    fn a_good_extension_has_no_problems() {
        assert!(check(&Lockstep::DEFAULT, MANIFEST, RP_MANIFEST, RP_CONFIG, &[]).is_empty());
    }

    #[test]
    fn collapsed_layout_is_a_problem() {
        let collapsed = "{\n  \"version\": \"0.1.2\",\n  \"uses\": [\"notify\"]\n}\n";
        let p = check(&Lockstep::DEFAULT, collapsed, RP_MANIFEST, RP_CONFIG, &[]);
        assert_eq!(p.len(), 1);
        assert!(
            p[0].contains("not in the layout release-please writes"),
            "{p:?}"
        );
    }

    #[test]
    fn missing_trailing_newline_is_a_problem() {
        let p = check(
            &Lockstep::DEFAULT,
            MANIFEST.trim_end(),
            RP_MANIFEST,
            RP_CONFIG,
            &[],
        );
        assert_eq!(p.len(), 1, "{p:?}");
    }

    #[test]
    fn non_semver_version_is_a_problem() {
        let manifest = "{\n  \"version\": \"0.1\"\n}\n";
        let rp = "{\n  \"apps/x\": \"0.1\"\n}\n";
        let p = check(&Lockstep::DEFAULT, manifest, rp, RP_CONFIG, &[]);
        assert_eq!(p, ["vitruvian-tool.json's version \"0.1\" is not X.Y.Z"]);
    }

    #[test]
    fn release_please_mismatch_is_a_problem() {
        let rp = "{\"apps/x\": \"0.1.3\"}";
        let p = check(&Lockstep::DEFAULT, MANIFEST, rp, RP_CONFIG, &[]);
        assert_eq!(
            p,
            ["release-please says the version is 0.1.3, vitruvian-tool.json says 0.1.2"]
        );
    }

    #[test]
    fn unreleased_package_uses_initial_version() {
        let rp = "{\"apps/x\": \"0.0.0\"}";
        let config = r#"{"packages": {"apps/x": {"initial-version": "0.1.2", "extra-files": [
            {"type": "json", "path": "vitruvian-tool.json", "jsonpath": "$.version"}]}}}"#;
        assert!(check(&Lockstep::DEFAULT, MANIFEST, rp, config, &[]).is_empty());
        let no_initial = r#"{"packages": {"apps/x": {"extra-files": [
            {"type": "json", "path": "vitruvian-tool.json", "jsonpath": "$.version"}]}}}"#;
        let p = check(&Lockstep::DEFAULT, MANIFEST, rp, no_initial, &[]);
        assert_eq!(
            p,
            ["release-please says the version is , vitruvian-tool.json says 0.1.2"]
        );
    }

    #[test]
    fn missing_updater_is_a_problem() {
        for config in [
            r#"{"packages": {"apps/x": {}}}"#,
            r#"{"packages": {"apps/x": {"extra-files": [{"type": "json", "path": "vitruvian-tool.json", "jsonpath": "$.name"}]}}}"#,
            r#"{"packages": {"apps/x": {"extra-files": [{"type": "toml", "path": "vitruvian-tool.json", "jsonpath": "$.version"}]}}}"#,
            r#"{"packages": {"apps/x": {"extra-files": ["vitruvian-tool.json"]}}}"#,
        ] {
            let p = check(&Lockstep::DEFAULT, MANIFEST, RP_MANIFEST, config, &[]);
            assert_eq!(
                p,
                ["release-please-config.json does not update $.version in vitruvian-tool.json"],
                "{config}"
            );
        }
    }

    #[test]
    fn manifest_in_a_subfolder_needs_its_own_path() {
        let nested = Lockstep {
            manifest_path_in_package: "atrium-extension/vitruvian-tool.json",
            version_lines: &[],
        };
        let p = check(&nested, MANIFEST, RP_MANIFEST, RP_CONFIG, &[]);
        assert_eq!(
            p,
            ["release-please-config.json does not update $.version in atrium-extension/vitruvian-tool.json"]
        );
        let config = r#"{"packages": {"apps/x": {"extra-files": [
            {"type": "json", "path": "atrium-extension/vitruvian-tool.json", "jsonpath": "$.version"}]}}}"#;
        assert!(check(&nested, MANIFEST, RP_MANIFEST, config, &[]).is_empty());
    }

    #[test]
    fn version_lines_must_match() {
        let good = "x\npublic static let current = \"0.1.2\" // x-release-please-version\n";
        assert!(check(&WITH_SWIFT, MANIFEST, RP_MANIFEST, RP_CONFIG, &[good]).is_empty());
        let stale = "public static let current = \"0.1.1\" // x-release-please-version\n";
        let p = check(&WITH_SWIFT, MANIFEST, RP_MANIFEST, RP_CONFIG, &[stale]);
        assert_eq!(
            p,
            ["Version.swift does not match vitruvian-tool.json version 0.1.2"]
        );
    }

    #[test]
    fn problems_come_in_reading_order() {
        let manifest = "{\"version\": \"1\"}";
        let p = check(
            &WITH_SWIFT,
            manifest,
            RP_MANIFEST,
            r#"{"packages": {"a": {}}}"#,
            &[""],
        );
        assert_eq!(p.len(), 5, "{p:?}");
        assert!(p[0].contains("layout"));
        assert!(p[1].contains("is not X.Y.Z"));
        assert!(p[2].starts_with("Version.swift"));
        assert!(p[3].starts_with("release-please says"));
        assert!(p[4].contains("does not update"));
    }

    #[test]
    fn unparseable_files_are_errors() {
        let no =
            |m: &str, rp: &str, c: &str| problems(&Lockstep::DEFAULT, m, rp, c, &[]).unwrap_err();
        assert!(
            no("{", RP_MANIFEST, RP_CONFIG).starts_with("vitruvian-tool.json is not valid JSON")
        );
        assert!(
            no(MANIFEST, "{", RP_CONFIG).starts_with("cannot parse .release-please-manifest.json")
        );
        assert!(
            no(MANIFEST, RP_MANIFEST, "{").starts_with("cannot parse release-please-config.json")
        );
        assert_eq!(
            no(MANIFEST, RP_MANIFEST, "{\"packages\": {}}"),
            "no package in release-please-config.json"
        );
    }

    #[test]
    fn assert_lockstep_reads_from_env() {
        let dir = scratch_dir("lockstep_env");
        for (name, body) in [
            ("m.json", MANIFEST),
            ("rp.json", RP_MANIFEST),
            ("c.json", RP_CONFIG),
        ] {
            fs::write(dir.join(name), body).unwrap();
        }
        // A stand-in environment, so the test never touches the process
        // environment the other tests share.
        let paths: std::collections::HashMap<&str, String> = [
            ("MANIFEST_PATH", "m.json"),
            ("RP_MANIFEST_PATH", "rp.json"),
            ("RP_CONFIG_PATH", "c.json"),
        ]
        .into_iter()
        .map(|(var, name)| (var, dir.join(name).to_str().unwrap().to_string()))
        .collect();
        let env = |key: &str| paths.get(key).cloned();
        assert_lockstep_with_env(&Lockstep::DEFAULT, &env);
        let result = std::panic::catch_unwind(|| {
            const MISSING: Lockstep = Lockstep {
                manifest_path_in_package: "vitruvian-tool.json",
                version_lines: &[VersionLine {
                    path_env: "ATRIUM_EXTENSION_SCRIPTS_UNSET_VAR",
                    label: "x",
                    template: "{version}",
                }],
            };
            assert_lockstep_with_env(&MISSING, &env);
        });
        assert!(result.is_err());
    }
}
