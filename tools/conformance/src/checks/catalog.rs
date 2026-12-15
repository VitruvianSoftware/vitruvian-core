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

//! Catalog conformance checks, ported from `check.sh` lines 782-978.
//!
//! Validates that:
//!  - Cataloged deps use `"catalog:"` (or a concrete range in exempt workspaces).
//!  - Exempt (standalone-built) workspaces never use `"workspace:"`.
//!  - Every catalog entry is referenced by at least one workspace.
//!  - Deps appearing in 2+ files with 2+ distinct ranges are flagged as drift
//!    candidates (advisory only).

use std::collections::{HashMap, HashSet};
use std::fs;

use crate::emit;
use crate::Context;

// ---------------------------------------------------------------------------
// Helpers: lightweight JSON line parsing (no serde)
// ---------------------------------------------------------------------------

/// Extract `"key": "value"` pairs from a JSON file's text, line by line.
/// Matches the same regex the bash awk uses:
///   `^[[:space:]]*"[^"]+"[[:space:]]*:[[:space:]]*"[^"]*"`
/// Returns (key, value) tuples.
fn extract_string_pairs(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for line in text.lines() {
        if let Some(pair) = parse_kv_line(line) {
            pairs.push(pair);
        }
    }
    pairs
}

/// Try to parse a single JSON line as `"key": "value"`, returning the
/// unquoted key and value.  Returns `None` for lines that are not simple
/// string-to-string mappings (arrays, objects, non-string values, comments).
fn parse_kv_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim_start();
    // Must start with `"`
    if !trimmed.starts_with('"') {
        return None;
    }
    // Find the closing quote of the key.
    let after_open = &trimmed[1..];
    let key_end = after_open.find('"')?;
    let key = &after_open[..key_end];
    if key.is_empty() {
        return None;
    }

    // After the key's closing quote we expect optional whitespace, then `:`,
    // then optional whitespace, then `"`.
    let rest = &after_open[key_end + 1..];
    let rest = rest.trim_start();
    let rest = rest.strip_prefix(':')?;
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('"')?;

    // Value runs up to the next unescaped `"`.
    let val_end = rest.find('"')?;
    let val = &rest[..val_end];

    Some((key.to_string(), val.to_string()))
}

// ---------------------------------------------------------------------------
// Helpers: exempt-workspace matching
// ---------------------------------------------------------------------------

/// Determine whether a workspace-relative package.json path falls under one of
/// the catalog-exempt prefixes.  Returns `Some(ws)` with the matched exempt
/// prefix, or `None` if the path is not exempt.
///
/// Mirrors the shell logic:
/// ```bash
/// _ws="${_rel%%/*}"
/// case " $CATALOG_EXEMPT " in *" $_ws "*) _exempt=1 ;; esac
/// for _ex in $CATALOG_EXEMPT; do
///   case "$_rel" in "$_ex"/*) _exempt=1; _ws="$_ex" ;; esac
/// done
/// ```
fn exempt_workspace<'a>(rel_path: &str, exempt: &'a [String]) -> Option<&'a str> {
    let first_seg = rel_path.split('/').next().unwrap_or(rel_path);
    let mut matched: Option<&str> = None;
    // First: match on the top-level directory name.
    for ex in exempt {
        if ex == first_seg {
            matched = Some(ex.as_str());
        }
    }
    // Second: match on a deeper path-prefix (overrides the first-segment match
    // so that the diagnostic message names the deeper prefix).
    for ex in exempt {
        if rel_path.starts_with(ex.as_str()) && rel_path[ex.len()..].starts_with('/') {
            matched = Some(ex.as_str());
        }
    }
    matched
}

// ---------------------------------------------------------------------------
// CHECK: catalog (check.sh lines 782-843)
// ---------------------------------------------------------------------------

/// For every `package.json`, check that deps listed in the pnpm catalog use
/// `"catalog:"` as their version — unless the workspace is catalog-exempt, in
/// which case a concrete range is required and `"catalog:"` is a failure.
pub fn check_catalog(ctx: &Context) {
    if ctx.catalog_names.is_empty() {
        return;
    }
    let catalog_set: HashSet<&str> = ctx.catalog_names.iter().map(|s| s.as_str()).collect();

    let pkgs = ctx.files.discover(&ctx.root, "package.json");
    for pkg in &pkgs {
        let text = match fs::read_to_string(pkg) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let rel = ctx.rel(pkg);
        let pairs = extract_string_pairs(&text);

        // Collect only the deps that are in the catalog.
        let catalog_decls: Vec<(&str, &str)> = pairs
            .iter()
            .filter(|(name, _)| catalog_set.contains(name.as_str()))
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();

        if catalog_decls.is_empty() {
            continue;
        }

        let exempt = exempt_workspace(&rel, &ctx.catalog_exempt);

        for (dep, val) in catalog_decls {
            if let Some(ws) = exempt {
                // Exempt workspaces: concrete range is correct; catalog: breaks
                // standalone/Docker build.
                if val.starts_with("catalog:") {
                    ctx.emit_fail(
                        "CATALOG",
                        &rel,
                        val,
                        "concrete",
                        &format!(
                            "'{dep}' uses catalog: but {ws} builds standalone \
                             (no workspace catalog at build time)"
                        ),
                        &format!(
                            "pin a concrete version of \"{dep}\" in {rel} \
                             — catalog: cannot resolve in the standalone/Docker build"
                        ),
                    );
                } else {
                    // Correct: concrete version in an exempt workspace → PIN (cyan).
                    ctx.rows.emit(
                        "CATALOG",
                        emit::GLYPH_PIN,
                        &ctx.colors.cyan,
                        &rel,
                        val,
                        "concrete",
                        &format!(
                            "exempt: {ws} builds standalone, so a concrete version \
                             is required (catalog: would break it)"
                        ),
                        "",
                    );
                    ctx.inc_pin();
                }
            } else {
                // Non-exempt: must use catalog:.
                if val.starts_with("catalog:") {
                    ctx.emit_ok("CATALOG", &rel, val, "catalog:", dep);
                } else {
                    ctx.emit_fail(
                        "CATALOG",
                        &rel,
                        val,
                        "catalog:",
                        &format!("'{dep}' is in the catalog but declared as a literal range here"),
                        &format!(
                            "set \"{dep}\": \"catalog:\" in {rel} \
                             (or a named \"catalog:<group>\" for intentional divergence)"
                        ),
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// CHECK: standalone workspace deps (check.sh lines 854-896)
// ---------------------------------------------------------------------------

/// Catalog-exempt packages that ship a Dockerfile build in an isolated Docker
/// context where monorepo workspace packages (`packages/*`) are not present.
/// Any `"workspace:*"` or `"workspace:^..."` dependency in such a package.json
/// breaks `docker build` → FAIL.
pub fn check_standalone_workspace_deps(ctx: &Context) {
    let pkgs = ctx.files.discover(&ctx.root, "package.json");
    for pkg in &pkgs {
        let rel = ctx.rel(pkg);
        let exempt = match exempt_workspace(&rel, &ctx.catalog_exempt) {
            Some(ws) => ws.to_string(),
            None => continue,
        };

        // Only flag packages that actually build in Docker.
        let ws_root = format!("{}/{}", ctx.root, exempt);
        let dockerfile = format!("{}/Dockerfile", ws_root);
        if !std::path::Path::new(&dockerfile).is_file() {
            continue;
        }

        let text = match fs::read_to_string(pkg) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let pairs = extract_string_pairs(&text);

        // Find deps using the workspace: protocol.
        let ws_decls: Vec<(&str, &str)> = pairs
            .iter()
            .filter(|(_, v)| v.starts_with("workspace:"))
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();

        for (dep, val) in ws_decls {
            ctx.emit_fail(
                "STANDALONE_DEPS",
                &rel,
                val,
                "non-workspace",
                &format!(
                    "'{dep}' uses workspace: but {exempt} builds standalone \
                     (no monorepo workspace packages in Docker context)"
                ),
                &format!(
                    "vendor or inline \"{dep}\" in {rel} \
                     — workspace: cannot resolve in standalone Docker build"
                ),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// CHECK: catalog orphan sweep (check.sh lines 903-923)
// ---------------------------------------------------------------------------

/// Every entry in the pnpm-workspace.yaml catalog must be declared by at least
/// one workspace's package.json.  An orphan entry is dead config.
pub fn catalog_orphan_sweep(ctx: &Context) {
    if ctx.catalog_names.is_empty() {
        return;
    }

    // Collect every dep name declared by any package.json (regardless of value
    // or exempt status).
    let pkgs = ctx.files.discover(&ctx.root, "package.json");
    let mut declared: HashSet<String> = HashSet::new();
    for pkg in &pkgs {
        let text = match fs::read_to_string(pkg) {
            Ok(t) => t,
            Err(_) => continue,
        };
        for (name, _) in extract_string_pairs(&text) {
            declared.insert(name);
        }
    }

    for dep in &ctx.catalog_names {
        if !declared.contains(dep.as_str()) {
            ctx.emit_fail(
                "CATALOG",
                "pnpm-workspace.yaml",
                "(unused)",
                "",
                &format!("catalog entry '{dep}' is declared by no workspace"),
                &format!("remove '{dep}' from the catalog in pnpm-workspace.yaml"),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// ADVISORY: shared deps not in the catalog (check.sh lines 947-978)
// ---------------------------------------------------------------------------

/// Dependency blocks the drift advisory reads (the shell awk's `indeps` set).
const DEP_SECTIONS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
];

/// Find deps that appear in 2+ package.json files with 2+ distinct version
/// ranges but are NOT in the catalog.  These are drift candidates — advisory
/// only, never a failure.
///
/// Only considers declarations inside `dependencies`, `devDependencies`,
/// `optionalDependencies`, or `peerDependencies` (parsed as JSON, so one-line
/// blocks such as `"dependencies": {}` are read correctly), and skips
/// `workspace:` / `catalog:` values.  Catalog-exempt workspaces are skipped
/// entirely, as in `check_catalog`: they install from their own lockfiles and
/// keep their upstream's ranges, so a difference there is not drift the
/// catalog could fix.
pub fn advisory_catalog(ctx: &Context) {
    let catalog_set: HashSet<&str> = ctx.catalog_names.iter().map(|s| s.as_str()).collect();
    let pkgs = ctx.files.discover(&ctx.root, "package.json");

    // For each dep name: the distinct ranges (first-seen order) and the
    // distinct files it appears in.
    #[derive(Default)]
    struct DepInfo {
        ranges: Vec<String>,
        files: HashSet<String>,
    }
    let mut deps: HashMap<String, DepInfo> = HashMap::new();

    for pkg in &pkgs {
        let rel = ctx.rel(pkg);
        if exempt_workspace(&rel, &ctx.catalog_exempt).is_some() {
            continue;
        }
        let text = match fs::read_to_string(pkg) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let json: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => continue,
        };

        for section in DEP_SECTIONS {
            let Some(block) = json.get(section).and_then(|b| b.as_object()) else {
                continue;
            };
            for (name, val) in block {
                let Some(val) = val.as_str() else {
                    continue;
                };
                // Skip catalog entries and workspace:/catalog: protocols.
                if catalog_set.contains(name.as_str())
                    || val.starts_with("workspace:")
                    || val.starts_with("catalog:")
                {
                    continue;
                }
                let info = deps.entry(name.clone()).or_default();
                if !info.ranges.iter().any(|r| r == val) {
                    info.ranges.push(val.to_string());
                }
                info.files.insert(pkg.clone());
            }
        }
    }

    // Collect candidates: 2+ distinct ranges AND 2+ distinct files.
    let mut candidates: Vec<(&str, &[String])> = deps
        .iter()
        .filter(|(_, info)| info.ranges.len() >= 2 && info.files.len() >= 2)
        .map(|(name, info)| (name.as_str(), info.ranges.as_slice()))
        .collect();

    // LC_ALL=C sort by dep name.
    candidates.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));

    for (dep, ranges) in candidates {
        let ranges_str = ranges.join(", ");
        ctx.rows.emit(
            "CAT_ADVISORY",
            emit::GLYPH_WARN,
            &ctx.colors.yellow,
            dep,
            "",
            "",
            &format!("declared in 2+ workspaces with differing ranges: {ranges_str}"),
            &format!(
                "converge and add '{dep}' to the catalog \
                 (or a named catalog if the split is intentional)"
            ),
        );
        ctx.inc_warn();
    }
}

// ---------------------------------------------------------------------------
// CHECK: TypeScript 6+ moduleResolution=node requires ignoreDeprecations=6.0
// ---------------------------------------------------------------------------

/// Parse `typescript:` version declarations from the `catalog:` (default) and
/// `catalogs:` (named) blocks of `pnpm-workspace.yaml`.
fn parse_workspace_typescript_catalog(
    workspace_yaml: &str,
) -> (Option<String>, HashMap<String, String>) {
    let content = match fs::read_to_string(workspace_yaml) {
        Ok(c) => c,
        Err(_) => return (None, HashMap::new()),
    };

    enum Block {
        Other,
        DefaultCatalog,
        NamedCatalogs,
    }

    let mut block = Block::Other;
    let mut current_group: Option<String> = None;
    let mut default_ts: Option<String> = None;
    let mut named_ts: HashMap<String, String> = HashMap::new();

    for line in content.lines() {
        let stripped = line.trim_start();
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }
        let indent = line.len() - stripped.len();
        if indent == 0 {
            current_group = None;
            let trimmed = line.trim();
            block = if trimmed == "catalog:" {
                Block::DefaultCatalog
            } else if trimmed == "catalogs:" {
                Block::NamedCatalogs
            } else {
                Block::Other
            };
            continue;
        }

        let Some(colon_pos) = stripped.find(':') else {
            continue;
        };
        let raw_key = stripped[..colon_pos]
            .trim()
            .trim_matches('"')
            .trim_matches('\'');
        let after_colon = stripped[colon_pos + 1..].trim();
        let val_part = after_colon.split('#').next().unwrap_or("").trim();

        match block {
            Block::DefaultCatalog => {
                if raw_key == "typescript" && !val_part.is_empty() {
                    let clean = val_part.trim_matches('"').trim_matches('\'');
                    default_ts = Some(clean.to_string());
                }
            }
            Block::NamedCatalogs => {
                if val_part.is_empty() {
                    current_group = Some(raw_key.to_string());
                } else if raw_key == "typescript" {
                    if let Some(ref grp) = current_group {
                        let clean = val_part.trim_matches('"').trim_matches('\'');
                        named_ts.insert(grp.clone(), clean.to_string());
                    }
                }
            }
            Block::Other => {}
        }
    }

    (default_ts, named_ts)
}

/// Extract the leading major version number from a TypeScript semver spec.
fn parse_ts_major(raw: &str) -> Option<u32> {
    let trimmed = raw
        .trim()
        .trim_start_matches(['^', '~', '>', '<', '=', 'v', ' ']);
    let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// Walk upward from `start_dir` to `root_dir` looking for the nearest
/// `package.json` declaring `"typescript"` and resolve `catalog:` references.
fn find_typescript_spec(
    start_dir: &std::path::Path,
    root_dir: &std::path::Path,
    default_ts: Option<&str>,
    named_ts: &HashMap<String, String>,
) -> Option<String> {
    let mut dir = Some(start_dir);
    while let Some(d) = dir {
        let pkg = d.join("package.json");
        if pkg.is_file() {
            if let Ok(text) = fs::read_to_string(&pkg) {
                for (k, v) in extract_string_pairs(&text) {
                    if k == "typescript" {
                        if v == "catalog:" {
                            return default_ts.map(str::to_string);
                        }
                        if let Some(group) = v.strip_prefix("catalog:") {
                            return named_ts.get(group).cloned();
                        }
                        return Some(v);
                    }
                }
            }
        }
        if d == root_dir {
            break;
        }
        dir = d.parent();
    }
    None
}

/// TypeScript 6.0+ turns `moduleResolution=node` (`node10`) into compile error
/// `TS5107` unless `"ignoreDeprecations": "6.0"` is set (or resolution is
/// migrated). Fail early when any `tsconfig*.json` pairs `moduleResolution` of
/// `node`/`node10` with a workspace resolving to TypeScript >= 6 without
/// `"ignoreDeprecations": "6.0"`.
pub fn check_ts6_module_resolution(ctx: &Context) {
    let (default_ts, named_ts) = parse_workspace_typescript_catalog(&ctx.workspace_yaml);
    let root_path = std::path::Path::new(&ctx.root);
    let json_files = ctx.files.discover(&ctx.root, "*.json");

    for path in &json_files {
        let p = std::path::Path::new(path);
        let filename = match p.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };
        if !filename.starts_with("tsconfig") || !filename.ends_with(".json") {
            continue;
        }
        let text = match fs::read_to_string(p) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let pairs = extract_string_pairs(&text);
        let module_res = pairs
            .iter()
            .find(|(k, _)| k == "moduleResolution")
            .map(|(_, v)| v.to_ascii_lowercase());
        if !matches!(module_res.as_deref(), Some("node") | Some("node10")) {
            continue;
        }
        let ignore_dep = pairs
            .iter()
            .find(|(k, _)| k == "ignoreDeprecations")
            .map(|(_, v)| v.as_str());
        if ignore_dep == Some("6.0") {
            let rel = ctx.rel(path);
            ctx.emit_ok(
                "CATALOG",
                &rel,
                "ignoreDeprecations=6.0",
                "ignoreDeprecations=6.0",
                "ts6-moduleResolution",
            );
            continue;
        }
        let start_dir = p.parent().unwrap_or(root_path);
        let Some(ts_spec) =
            find_typescript_spec(start_dir, root_path, default_ts.as_deref(), &named_ts)
        else {
            continue;
        };
        if let Some(major) = parse_ts_major(&ts_spec) {
            if major >= 6 {
                let rel = ctx.rel(path);
                ctx.emit_fail(
                    "CATALOG",
                    &rel,
                    "moduleResolution=node (TS 6+)",
                    "ignoreDeprecations=6.0 or nodenext/bundler",
                    &format!("TypeScript {ts_spec} rejects moduleResolution=node/node10 (TS5107)"),
                    &format!(
                        "set \"ignoreDeprecations\": \"6.0\" or migrate moduleResolution in {rel}"
                    ),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(files: &[(&str, &str)]) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "conformance-catalog-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        for (rel, body) in files {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        dir
    }

    fn run_ts6_check(files: &[(&str, &str)]) -> (u32, String) {
        let dir = repo(files);
        let ctx = Context::for_root(dir.to_str().unwrap());
        check_ts6_module_resolution(&ctx);
        let out = (ctx.fail_count.get(), ctx.rows.get("CATALOG"));
        let _ = fs::remove_dir_all(&dir);
        out
    }

    fn pkg(deps: &str) -> String {
        // Multi-line, the common package.json layout.
        format!("{{\n  \"name\": \"t\",\n  \"dependencies\": {{\n    {deps}\n  }}\n}}\n")
    }

    fn run_advisory(files: &[(&str, &str)], exempt: &[&str]) -> (u32, String) {
        let dir = repo(files);
        let mut ctx = Context::for_root(dir.to_str().unwrap());
        ctx.catalog_exempt = exempt.iter().map(|s| s.to_string()).collect();
        advisory_catalog(&ctx);
        let out = (ctx.warn_count.get(), ctx.rows.get("CAT_ADVISORY"));
        let _ = fs::remove_dir_all(&dir);
        out
    }

    const EXEMPT: &[&str] = &["vendor/up-a", "vendor/up-b"];

    #[test]
    fn advisory_ignores_two_exempt_workspaces_with_differing_ranges() {
        let (warn, rows) = run_advisory(
            &[
                ("vendor/up-a/package.json", &pkg("\"webpack\": \"5.107.2\"")),
                ("vendor/up-b/package.json", &pkg("\"webpack\": \"5.113.0\"")),
            ],
            EXEMPT,
        );
        assert_eq!(warn, 0, "{rows}");
    }

    #[test]
    fn advisory_ignores_exempt_vs_non_exempt_differing_ranges() {
        let (warn, rows) = run_advisory(
            &[
                ("vendor/up-a/package.json", &pkg("\"fflate\": \"^0.8.4\"")),
                ("apps/app/package.json", &pkg("\"fflate\": \"^0.8.3\"")),
            ],
            EXEMPT,
        );
        assert_eq!(warn, 0, "{rows}");
    }

    #[test]
    fn advisory_flags_drift_between_two_non_exempt_workspaces() {
        let (warn, rows) = run_advisory(
            &[
                ("vendor/up-a/package.json", &pkg("\"vue\": \"^3.5.40\"")),
                ("apps/one/package.json", &pkg("\"vue\": \"^3.5.43\"")),
                ("apps/two/package.json", &pkg("\"vue\": \"^3.5.47\"")),
            ],
            EXEMPT,
        );
        assert_eq!(warn, 1, "{rows}");
        assert!(rows.contains("vue"), "{rows}");
        assert!(!rows.contains("3.5.40"), "exempt range leaked: {rows}");
    }

    #[test]
    fn advisory_reads_one_line_and_nested_blocks_as_json() {
        // A one-line empty block followed by a nested non-dep object used to
        // leave the line scanner inside a dep block, counting config keys as
        // dependencies; a one-line non-empty block was skipped entirely.
        let a =
            "{\n  \"dependencies\": {},\n  \"config\": {\n    \"left-pad\": \"1.0.0\"\n  }\n}\n";
        let b = "{\n  \"devDependencies\": { \"left-pad\": \"^1.3.0\" }\n}\n";
        let d = "{\n  \"dependencies\": {\n    \"left-pad\": \"^1.3.0\"\n  }\n}\n";
        let (warn, rows) = run_advisory(
            &[("apps/one/package.json", a), ("apps/four/package.json", d)],
            &[],
        );
        assert_eq!(warn, 0, "config key counted as a dependency: {rows}");

        let c = "{\n  \"peerDependencies\": { \"left-pad\": \"^1.0.0\" }\n}\n";
        let (warn, rows) = run_advisory(
            &[("apps/two/package.json", b), ("apps/three/package.json", c)],
            &[],
        );
        assert_eq!(warn, 1, "one-line blocks missed: {rows}");
    }

    const WS_YAML: &str =
        "catalog:\n  typescript: 6.0.3\ncatalogs:\n  backstage:\n    typescript: ~5.8.0\n";

    #[test]
    fn ts6_rejects_node_module_resolution_without_ignore_deprecations_6() {
        let (fail, rows) = run_ts6_check(&[
            ("pnpm-workspace.yaml", WS_YAML),
            (
                "packages/lib/package.json",
                "{\n  \"name\": \"@test/lib\",\n  \"devDependencies\": {\n    \"typescript\": \"catalog:\"\n  }\n}\n",
            ),
            (
                "packages/lib/tsconfig.json",
                "{\n  \"compilerOptions\": {\n    \"moduleResolution\": \"node\",\n    \"ignoreDeprecations\": \"5.0\"\n  }\n}\n",
            ),
        ]);
        assert_eq!(fail, 1, "{rows}");
        assert!(rows.contains("packages/lib/tsconfig.json"), "{rows}");
    }

    #[test]
    fn ts6_accepts_node_module_resolution_with_ignore_deprecations_6() {
        let (fail, rows) = run_ts6_check(&[
            ("pnpm-workspace.yaml", WS_YAML),
            (
                "packages/lib/package.json",
                "{\n  \"name\": \"@test/lib\",\n  \"devDependencies\": {\n    \"typescript\": \"catalog:\"\n  }\n}\n",
            ),
            (
                "packages/lib/tsconfig.json",
                "{\n  \"compilerOptions\": {\n    \"moduleResolution\": \"node\",\n    \"ignoreDeprecations\": \"6.0\"\n  }\n}\n",
            ),
        ]);
        assert_eq!(fail, 0, "{rows}");
    }

    #[test]
    fn ts5_allows_node_module_resolution_without_ignore_deprecations_6() {
        let (fail, rows) = run_ts6_check(&[
            ("pnpm-workspace.yaml", WS_YAML),
            (
                "apps/backstage/package.json",
                "{\n  \"name\": \"@test/backstage\",\n  \"devDependencies\": {\n    \"typescript\": \"catalog:backstage\"\n  }\n}\n",
            ),
            (
                "apps/backstage/tsconfig.json",
                "{\n  \"compilerOptions\": {\n    \"moduleResolution\": \"node\"\n  }\n}\n",
            ),
            (
                "examples/legacy/package.json",
                "{\n  \"name\": \"@test/legacy\",\n  \"devDependencies\": {\n    \"typescript\": \"^5.0.0\"\n  }\n}\n",
            ),
            (
                "examples/legacy/tsconfig.json",
                "{\n  \"compilerOptions\": {\n    \"moduleResolution\": \"node\"\n  }\n}\n",
            ),
        ]);
        assert_eq!(fail, 0, "{rows}");
    }
}
