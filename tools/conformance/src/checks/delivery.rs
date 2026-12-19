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

//! Delivery orchestrator, deploy durable-base, sequencer gate, local-path
//! leak and deleted-workflow-reference checks, ported from check.sh.

use crate::Context;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// The Phase-3 hard floor: every workflow that may still mutate state WITHOUT
/// being generated, frozen here. The delivery-legacy list may only SHRINK.
const DELIVERY_LEGACY_FLOOR: &[&str] = &[
    ".github/workflows/_deploy-cloud-run.yaml",
    ".github/workflows/_foundation-pulumi-deploy.yaml",
    ".github/workflows/_identity-stack-apply.yaml",
    ".github/workflows/_repo-config-apply.yaml",
    ".github/workflows/_zitadel-pulumi-apply.yaml",
    ".github/workflows/foundation-release.yaml",
    ".github/workflows/sentry-apply.yaml",
    ".github/workflows/vitruvian-tabs-data-stack.yaml",
    ".github/workflows/vitruvian-tabs-release.yaml",
    ".github/workflows/zitadel-apps-relay-apply.yaml",
];

/// Regex string for state-mutating invocations (used only in emit text).
const DELIVERY_SIDE_EFFECT_RE: &str = r"pulumi up|guarded[-_]up|bazel run .*:(deploy|up|apply)|helm push|gh release upload|docker push|oci_push|tools/charts/publish\.sh";

/// Workflows Phase 3 deleted — references in living docs are failures.
const DELIVERY_DELETED_WORKFLOWS: &[&str] = &[
    "delivery.yaml",
    "oauth-user-inspector-deploy.yaml",
    "tabula-deploy.yaml",
    "tabula-dev-latest.yaml",
    "charts-publish.yml",
    "tabula-build-stack.yaml",
    "copybara-sync-auth-apply.yaml",
    "tabula-identity-stack.yaml",
    "oauth-user-inspector-identity-stack.yaml",
    "_deploy-gate.yaml",
];

// ---------------------------------------------------------------------------
// Side-effect matcher (port of DELIVERY_SIDE_EFFECT_RE grep -qE)
// ---------------------------------------------------------------------------

/// Returns true when `line` matches the DELIVERY_SIDE_EFFECT_RE extended regex.
fn matches_side_effect(line: &str) -> bool {
    if line.contains("pulumi up") {
        return true;
    }
    // //tools/pulumi:guarded-up runs `pulumi up` behind the plan guard; a
    // workflow that calls it applies a stack even with no `pulumi up` text.
    if line.contains("guarded-up") || line.contains("guarded_up") {
        return true;
    }
    if line.contains("helm push") {
        return true;
    }
    if line.contains("gh release upload") {
        return true;
    }
    if line.contains("docker push") {
        return true;
    }
    if line.contains("oci_push") {
        return true;
    }
    if line.contains("tools/charts/publish.sh") {
        return true;
    }
    // `bazel run .*:(deploy|up|apply)` — keep prefix matching for `:deploy`,
    // `:up` and `:apply`, exempting only the exact `:update` and `:upload`
    // suffixes so a future `:deployProd` or `:deploy2` is still caught.
    if line.contains("bazel run ") {
        if line.contains(":deploy") || line.contains(":apply") || has_up_side_effect(line) {
            return true;
        }
    }
    false
}

fn has_up_side_effect(line: &str) -> bool {
    let mut rest = line;
    while let Some(idx) = rest.find(":up") {
        let from_colon = &rest[idx..];
        let end = from_colon[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+')))
            .map(|off| 1 + off)
            .unwrap_or(from_colon.len());
        let target_suffix = &from_colon[..end];
        if target_suffix != ":update" && target_suffix != ":upload" {
            return true;
        }
        rest = &from_colon[end..];
    }
    false
}

/// Returns true when the file at `path` contains at least one line matching
/// the side-effect regex.
fn file_matches_side_effect(path: &str) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    text.lines().any(matches_side_effect)
}

// ---------------------------------------------------------------------------
// Helpers: BUILD file discovery + delivery() block parsing
// ---------------------------------------------------------------------------

/// Directories pruned during the BUILD-file walk.
const PRUNE_DIRS: &[&str] = &["node_modules", ".git", ".claude", ".worktrees", ".agents"];

fn should_prune(name: &str) -> bool {
    PRUNE_DIRS.contains(&name) || name.starts_with("bazel-")
}

/// Find every BUILD / BUILD.bazel file under `root` that contains a line
/// starting with `delivery(`. Returns absolute paths, sorted.
fn delivery_declaring_files(root: &str) -> Vec<String> {
    let mut out = Vec::new();
    walk_for_build(Path::new(root), &mut out);
    out.sort_unstable();

    // Filter to only files containing `^delivery(`.
    out.retain(|path| {
        if let Ok(text) = fs::read_to_string(path) {
            text.lines().any(|l| l.starts_with("delivery("))
        } else {
            false
        }
    });
    out
}

fn walk_for_build(dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut sorted: Vec<fs::DirEntry> = entries.filter_map(|e| e.ok()).collect();
    sorted.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    for entry in sorted {
        let name = match entry.file_name().into_string() {
            Ok(s) => s,
            Err(_) => continue,
        };
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if ft.is_dir() {
            if should_prune(&name) {
                continue;
            }
            walk_for_build(&entry.path(), out);
        } else if ft.is_file() && (name == "BUILD" || name == "BUILD.bazel") {
            if let Some(s) = entry.path().to_str() {
                out.push(s.to_string());
            }
        }
    }
}

/// A parsed delivery() declaration: file (relative), unit name, run label.
struct DeliveryDecl {
    file: String,
    name: String,
    run: String,
}

/// Parse delivery() blocks from the given BUILD files. Returns a list of
/// (file_rel, name, run) declarations.
fn parse_delivery_decls(root: &str, build_files: &[String]) -> Vec<DeliveryDecl> {
    let mut decls = Vec::new();
    let root_prefix = if root.ends_with('/') {
        root.to_string()
    } else {
        format!("{}/", root)
    };

    for bf in build_files {
        let rel = bf.strip_prefix(&root_prefix).unwrap_or(bf).to_string();
        let Ok(text) = fs::read_to_string(bf) else {
            continue;
        };

        let mut in_d = false;
        let mut nm = String::new();
        let mut rn = String::new();
        for line in text.lines() {
            if line.starts_with("delivery(") {
                in_d = true;
                nm.clear();
                rn.clear();
                continue;
            }
            if in_d && line.starts_with(')') {
                decls.push(DeliveryDecl {
                    file: rel.clone(),
                    name: nm.clone(),
                    run: rn.clone(),
                });
                in_d = false;
                continue;
            }
            if in_d {
                let trimmed = line.trim();
                if nm.is_empty() {
                    if let Some(v) = extract_starlark_string(trimmed, "name") {
                        nm = v;
                    }
                }
                if let Some(v) = extract_starlark_string(trimmed, "run") {
                    rn = v;
                }
            }
        }
    }
    decls
}

/// Extract value from `key = "value"` in a trimmed BUILD line.
fn extract_starlark_string(trimmed: &str, key: &str) -> Option<String> {
    // Pattern: key followed by optional spaces, `=`, optional spaces, `"`
    let prefix = format!("{} = \"", key);
    let alt_prefix = format!("{}=\"", key);
    let rest = if let Some(r) = trimmed.strip_prefix(&prefix) {
        r
    } else if let Some(r) = trimmed.strip_prefix(&alt_prefix) {
        r
    } else {
        // Allow tabs: `key\t=\t"`
        if !trimmed.starts_with(key) {
            return None;
        }
        let after_key = &trimmed[key.len()..];
        let after_ws = after_key.trim_start();
        let after_eq = after_ws.strip_prefix('=')?;
        let after_ws2 = after_eq.trim_start();
        after_ws2.strip_prefix('"')?
    };
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Generated delivery workflows: `.github/workflows/delivery-<app>.yaml` for
/// every `app = "..."` a delivery() block declares. Derived from declarations.
fn delivery_generated_workflows(root: &str) -> Vec<String> {
    let build_files = delivery_declaring_files(root);
    let mut apps = BTreeSet::new();
    for bf in &build_files {
        let Ok(text) = fs::read_to_string(bf) else {
            continue;
        };
        let mut in_d = false;
        for line in text.lines() {
            if line.starts_with("delivery(") {
                in_d = true;
                continue;
            }
            if in_d && line.starts_with(')') {
                in_d = false;
                continue;
            }
            if in_d {
                let trimmed = line.trim();
                if let Some(v) = extract_starlark_string(trimmed, "app") {
                    apps.insert(v);
                }
            }
        }
    }
    apps.into_iter()
        .map(|a| format!(".github/workflows/delivery-{}.yaml", a))
        .collect()
}

/// Target names a macro generates, read from tools/pulumi/defs.bzl.
fn delivery_macro_targets(root: &str) -> Vec<String> {
    let path = format!("{}/tools/pulumi/defs.bzl", root);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut targets = Vec::new();
    let mut in_subcmds = false;
    for line in text.lines() {
        if line.starts_with("_SUBCOMMANDS = [") {
            in_subcmds = true;
            continue;
        }
        if in_subcmds {
            if line.starts_with(']') {
                in_subcmds = false;
                continue;
            }
            // Strip comments.
            let l = if let Some(idx) = line.find('#') {
                &line[..idx]
            } else {
                line
            };
            let cleaned = l.replace(['"', ','], "").trim().to_string();
            if !cleaned.is_empty() {
                targets.push(cleaned);
            }
            continue;
        }
        // `name = "..."` at any level.
        if let Some(v) = extract_starlark_string(line.trim(), "name") {
            targets.push(v);
        }
    }
    targets
}

// ---------------------------------------------------------------------------
// Workflow scanning helpers
// ---------------------------------------------------------------------------

fn list_workflow_files(workflows_dir: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(workflows_dir) else {
        return Vec::new();
    };
    let mut files: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            if (name.ends_with(".yaml") || name.ends_with(".yml")) && e.file_type().ok()?.is_file()
            {
                Some(e.path().to_string_lossy().to_string())
            } else {
                None
            }
        })
        .collect();
    files.sort_unstable();
    files
}

// ---------------------------------------------------------------------------
// check_delivery  (group "delivery", lines 2241-2462)
// ---------------------------------------------------------------------------

pub fn check_delivery(ctx: &Context) {
    let build_files = delivery_declaring_files(&ctx.root);
    let decls = parse_delivery_decls(&ctx.root, &build_files);

    // --- (a) declarations ---------------------------------------------------
    if decls.is_empty() {
        ctx.emit_fail(
            "delivery",
            "tools/delivery/defs.bzl",
            "0 declarations",
            ">=1",
            "no delivery() block found in any BUILD file -- the macro, the buildifier formatting, or this parser drifted, and arms (a)+(b) are checking nothing",
            "confirm a delivery() call still starts at column 0 in a BUILD file (e.g. oauth-user-inspector/infra/app/BUILD)",
        );
    } else {
        let mut seen_units: Vec<String> = Vec::new();
        let macro_targets = delivery_macro_targets(&ctx.root);

        for d in &decls {
            if d.name.is_empty() {
                ctx.emit_fail(
                    "delivery",
                    &d.file,
                    "(no name)",
                    "name = \"...\"",
                    "a delivery() block declares no name -- it can never be addressed, gated or rolled back",
                    &format!(
                        "add name = \"<unit>\" to the delivery() call in {}",
                        d.file
                    ),
                );
                continue;
            }

            // (a) unique names
            if seen_units.contains(&d.name) {
                ctx.emit_fail(
                    "delivery",
                    &d.file,
                    &d.name,
                    "unique",
                    "duplicate delivery unit name -- both render the same job id, and YAML keeps only the last, so one unit silently stops being delivered",
                    "rename one of the units; delivery() names are the repo-wide handle for gating, promotion and rollback",
                );
                continue;
            }
            seen_units.push(d.name.clone());

            // (b) run label resolves
            if !(d.run.starts_with("//") && d.run.contains(':')) {
                ctx.emit_fail(
                    "delivery",
                    &d.file,
                    &d.name,
                    "//pkg:target",
                    &format!(
                        "run = \"{}\" is not an absolute Bazel label -- the generated job would fail at 'bazel run' time, i.e. mid-deploy",
                        d.run
                    ),
                    &format!(
                        "set run = \"//<package>:<target>\" on the {} delivery() block",
                        d.name
                    ),
                );
                continue;
            }

            let without_slashes = d.run.strip_prefix("//").unwrap();
            let pkg = without_slashes.split(':').next().unwrap_or("");
            let tgt = without_slashes.rsplit(':').next().unwrap_or("");
            let pkg_dir = format!("{}/{}", ctx.root, pkg);
            let mut dbuild = String::new();
            for cand in &[
                format!("{}/{}/BUILD", ctx.root, pkg),
                format!("{}/{}/BUILD.bazel", ctx.root, pkg),
            ] {
                if Path::new(cand).is_file() {
                    dbuild = cand.clone();
                    break;
                }
            }

            if !Path::new(&pkg_dir).is_dir() {
                ctx.emit_fail(
                    "delivery",
                    &d.file,
                    &d.name,
                    &d.run,
                    &format!(
                        "the run target's package directory ({}) does not exist -- the unit points at a package that moved or was never there",
                        pkg
                    ),
                    &format!(
                        "fix run = on the {} delivery() block, or move the target back to //{}",
                        d.name, pkg
                    ),
                );
            } else if dbuild.is_empty() {
                ctx.emit_fail(
                    "delivery",
                    &d.file,
                    &d.name,
                    &d.run,
                    &format!(
                        "{} has no BUILD file, so //{}:{} is not a Bazel package at all",
                        pkg, pkg, tgt
                    ),
                    &format!(
                        "add a BUILD file declaring {} in {}, or repoint run = on the {} delivery() block",
                        tgt, pkg, d.name
                    ),
                );
            } else {
                let dbuild_content = fs::read_to_string(&dbuild).unwrap_or_default();
                let dbuild_rel = ctx.rel(&dbuild);
                let target_literal = format!("name = \"{}\"", tgt);
                if dbuild_content.contains(&target_literal) {
                    ctx.emit_ok(
                        "delivery",
                        &d.file,
                        &d.name,
                        &d.run,
                        &format!("run target declared literally in {}", dbuild_rel),
                    );
                } else if macro_targets.contains(&tgt.to_string())
                    && dbuild_content.contains("pulumi_project(")
                {
                    ctx.emit_ok(
                        "delivery",
                        &d.file,
                        &d.name,
                        &d.run,
                        &format!("run target generated by pulumi_project() in {}", dbuild_rel),
                    );
                } else {
                    ctx.emit_fail(
                        "delivery",
                        &d.file,
                        &d.name,
                        &d.run,
                        &format!(
                            "{} declares no target named '{}' (and no macro in it is known to generate one) -- the generated job would fail at 'bazel run' time",
                            dbuild_rel, tgt
                        ),
                        &format!(
                            "fix run = on the {} delivery() block, or declare {} in {}",
                            d.name, tgt, dbuild_rel
                        ),
                    );
                }
            }
        }
    }

    // --- (c) side-effect firewall -------------------------------------------
    let gen_wfs = delivery_generated_workflows(&ctx.root);
    let mut sidefx_seen: Vec<String> = Vec::new();
    let mut sidefx_count = 0u32;

    let wf_dir = &ctx.workflows_dir;
    if Path::new(wf_dir).is_dir() {
        for wf_path in &list_workflow_files(wf_dir) {
            let basename = Path::new(wf_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            let wf_rel = format!(".github/workflows/{}", basename);

            if !file_matches_side_effect(wf_path) {
                continue;
            }
            sidefx_count += 1;
            sidefx_seen.push(wf_rel.clone());

            if gen_wfs.contains(&wf_rel) {
                ctx.emit_ok(
                    "delivery",
                    &wf_rel,
                    "generated",
                    "generated",
                    "an app's generated delivery workflow is the sanctioned side-effect path",
                );
                continue;
            }

            // Check legacy TSV.
            let legacy_path = format!("{}/tools/conformance/delivery-legacy.tsv", ctx.root);
            let mut justification = String::new();
            if let Ok(legacy_text) = fs::read_to_string(&legacy_path) {
                for line in legacy_text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    let parts: Vec<&str> = line.splitn(2, '\t').collect();
                    if parts.first().copied() == Some(wf_rel.as_str()) {
                        justification = parts.get(1).unwrap_or(&"").to_string();
                        break;
                    }
                }
            }

            if !justification.is_empty() {
                ctx.emit_pin(
                    "delivery",
                    &wf_rel,
                    "legacy",
                    "orchestrated",
                    &justification,
                );
            } else {
                ctx.emit_fail(
                    "delivery",
                    &wf_rel,
                    "unlisted",
                    "orchestrated",
                    &format!(
                        "this workflow mutates state (matches: {}) but is neither an app's generated delivery workflow nor a declared legacy exception -- it is a delivery path outside the orchestrator's gating, ladder and kill switch (#1794)",
                        DELIVERY_SIDE_EFFECT_RE
                    ),
                    "declare a delivery() unit and regenerate, or add to delivery-legacy.tsv with justification",
                );
            }
        }
    }

    if sidefx_count == 0 {
        ctx.emit_fail(
            "delivery",
            ".github/workflows",
            "0 matched",
            ">=1",
            "no workflow matched the state-mutation regex -- the pattern or the workflow layout changed, so the side-effect firewall is checking nothing",
            "confirm the deploy/apply/publish lanes still exist and update DELIVERY_SIDE_EFFECT_RE in tools/conformance/check.sh",
        );
    }

    // Stale legacy rows + hard floor.
    let legacy_path = format!("{}/tools/conformance/delivery-legacy.tsv", ctx.root);
    if let Ok(legacy_text) = fs::read_to_string(&legacy_path) {
        let mut floor_ok = 0u32;
        for line in legacy_text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.splitn(2, '\t').collect();
            let lfile = parts[0];

            if !sidefx_seen.iter().any(|s| s == lfile) {
                ctx.emit_fail(
                    "delivery",
                    lfile,
                    "legacy row",
                    "live match",
                    "listed as a pre-orchestrator legacy exception but the workflow no longer performs a state-mutating invocation (or no longer exists) -- stale exception",
                    "remove the row from tools/conformance/delivery-legacy.tsv",
                );
            }

            // (e) Hard floor.
            if !DELIVERY_LEGACY_FLOOR.contains(&lfile) {
                ctx.emit_fail(
                    "delivery",
                    lfile,
                    "new legacy row",
                    "delivery() unit",
                    "not in the Phase-3 hard floor: the delivery-legacy list may only SHRINK, and this row would add a state-mutating workflow outside the orchestrator's gating, ladder and kill switch (#1794)",
                    "declare a delivery() unit next to the code and regenerate ('bazel run //tools/ci:gen') instead of adding a row; widening DELIVERY_LEGACY_FLOOR in tools/conformance/check.sh is a reviewed decision about the orchestrator's scope (spec §3 non-goals), not a workflow-authoring step",
                );
            } else {
                floor_ok += 1;
            }
        }
        if floor_ok > 0 {
            ctx.emit_ok(
                "delivery",
                "delivery-legacy.tsv",
                &format!("{} rows", floor_ok),
                "<= frozen floor",
                "every legacy exception is inside the Phase-3 hard floor; the list can only shrink from here",
            );
        }
    }

    // --- (d) §6.1 kill switch -----------------------------------------------
    if gen_wfs.is_empty() {
        ctx.emit_fail(
            "delivery",
            "tools/delivery/defs.bzl",
            "0 apps",
            ">=1",
            "no delivery() block declares an app = \"...\" -- the macro or this parser drifted, so no generated workflow is checked at all",
            "confirm the delivery() calls still carry app = \"<app>\" on its own line",
        );
    }
    for genrel in &gen_wfs {
        let genwf = format!("{}/{}", ctx.root, genrel);
        if !Path::new(&genwf).is_file() {
            ctx.emit_fail(
                "delivery",
                genrel,
                "missing",
                "generated",
                "a delivery() block declares this app, but its generated workflow is gone -- nothing renders the app's units, and the orchestrator has no entry point for them",
                &format!("run 'bazel run //tools/ci:gen' and commit {}", genrel),
            );
        } else {
            let content = fs::read_to_string(&genwf).unwrap_or_default();
            if !content.contains("GENERATED by 'bazel run //tools/ci:gen'") {
                ctx.emit_fail(
                    "delivery",
                    genrel,
                    "hand-written",
                    "generated",
                    "the delivery workflow has lost its GENERATED banner -- it is being maintained by hand, which the next 'bazel run //tools/ci:gen' silently reverts",
                    "regenerate with 'bazel run //tools/ci:gen'; put real changes in the delivery() declarations or //tools/delivery/gen",
                );
            } else if !content.contains("DELIVERY_ORCHESTRATOR_ENABLED == 'true'") {
                ctx.emit_fail(
                    "delivery",
                    genrel,
                    "no kill switch",
                    "vars gate",
                    "the orchestrate job does not carry the DELIVERY_ORCHESTRATOR_ENABLED condition -- spec §6.1 rollback level 1 (disable by flipping a repo variable, no commit) does not exist",
                    "restore the job-level if: vars.DELIVERY_ORCHESTRATOR_ENABLED == 'true' in //tools/delivery/gen and regenerate",
                );
            } else {
                ctx.emit_ok(
                    "delivery",
                    genrel,
                    "kill switch",
                    "vars gate",
                    "generated, and disableable by flipping DELIVERY_ORCHESTRATOR_ENABLED (spec §6.1 rollback level 1)",
                );
            }
        }
    }

    // Stale generated workflows: on disk but not declared.
    if Path::new(wf_dir).is_dir() {
        for wf_path in &list_workflow_files(wf_dir) {
            let basename = Path::new(wf_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if !basename.starts_with("delivery") || !basename.ends_with(".yaml") {
                continue;
            }
            let wf_rel = format!(".github/workflows/{}", basename);
            if gen_wfs.contains(&wf_rel) {
                continue;
            }
            let content = fs::read_to_string(wf_path).unwrap_or_default();
            if !content.contains("GENERATED by 'bazel run //tools/ci:gen'") {
                continue;
            }
            ctx.emit_fail(
                "delivery",
                &wf_rel,
                "stale",
                "an app's workflow",
                "a generated delivery workflow that no delivery() app accounts for -- it still triggers on every push and release, delivering units nothing declares into it",
                "run 'bazel run //tools/ci:gen', which removes it, and commit the deletion",
            );
        }
    }
}

// ---------------------------------------------------------------------------
// check_no_local_paths  (group "localpath", lines 2464-2502)
// ---------------------------------------------------------------------------

pub fn check_no_local_paths(ctx: &Context) {
    // Check root is a git repo.
    let git_check = Command::new("git")
        .args(["-C", &ctx.root, "rev-parse", "--git-dir"])
        .output();
    match git_check {
        Ok(out) if out.status.success() => {}
        _ => {
            ctx.emit_fail(
                "localpath",
                "tree",
                "not a git repo",
                "scannable",
                "the leaked-local-path guard cannot scan - it would report green without looking",
                &format!("check $ROOT ({}) is the git worktree", ctx.root),
            );
            return;
        }
    }

    let grep_result = Command::new("git")
        .args([
            "-C",
            &ctx.root,
            "grep",
            "-nI",
            "-E",
            r#"\.claude-worktrees/|/(Users|home)/[^/ "]+/[^ "]*vitruvian-core"#,
            "--",
            "*.yaml",
            "*.yml",
            "*.json",
            "*.go",
            "*.ts",
            "*.tsx",
            "*.sh",
            "*.sky",
            "*.bzl",
        ])
        .output();

    let raw = match grep_result {
        Ok(out) => String::from_utf8_lossy(&out.stdout).to_string(),
        Err(_) => String::new(),
    };

    // Filter out self and docs/.
    let hits: Vec<&str> = raw
        .lines()
        .filter(|l| !l.is_empty())
        .filter(|l| !l.starts_with("tools/conformance/check.sh:"))
        .filter(|l| !l.starts_with("docs/") && !l.starts_with("devx/docs/"))
        .collect();

    if hits.is_empty() {
        ctx.emit_ok_uncounted(
            "localpath",
            "tree",
            "no local paths",
            "none",
            "no committed file embeds a developer machine path",
        );
        return;
    }

    for h in &hits {
        let file = h.split(':').next().unwrap_or(h);
        let rest = h
            .strip_prefix(file)
            .and_then(|s| s.strip_prefix(':'))
            .unwrap_or("");
        ctx.emit_fail(
            "localpath",
            file,
            "local path",
            "none",
            &format!("embeds a developer machine path: {}", rest),
            "remove it - if this file is generated, generate it with a real template, not a shell heredoc (zsh applies :a/:r history modifiers inside $var:word)",
        );
    }
    // Bash increments FAIL_COUNT only ONCE (outside the loop).
    // Our emit_fail increments per call, matching the way individual rows are
    // emitted but the bash also sets OVERALL_FAIL once. That's fine — the
    // per-row emits are the same.
}

// ---------------------------------------------------------------------------
// check_deploy_sequencer_gate  (group "gate", lines 1803-1869)
// ---------------------------------------------------------------------------

pub fn check_deploy_sequencer_gate(ctx: &Context) {
    // Check if tools/deploy/ is allowlisted in the affected-targets source.
    let at_path = format!("{}/tools/ci/src/affected_targets/lib.rs", ctx.root);
    let at_text = fs::read_to_string(&at_path).unwrap_or_default();
    // grep -o "\^tools/([^']*)" then check for |deploy/|
    let allow = {
        let mut found = String::new();
        if let Some(idx) = at_text.find("^tools/(") {
            let rest = &at_text[idx..];
            if let Some(end) = rest.find('\'').or_else(|| rest.find('"')) {
                found = rest[..end].to_string();
            } else {
                found = rest.to_string();
            }
        }
        found
    };

    if !allow.contains("|deploy/|") {
        ctx.emit_ok_uncounted(
            "gate",
            "tools/deploy",
            "force-sweeps",
            "n/a",
            "tools/deploy is not allowlisted, so the global-impact guard still covers a sequencer change",
        );
        return;
    }

    let gen_wfs = delivery_generated_workflows(&ctx.root);
    let mut missing_parts: Vec<String> = Vec::new();
    let mut gen_callers: Vec<String> = Vec::new();

    if Path::new(&ctx.workflows_dir).is_dir() {
        for wf_path in &list_workflow_files(&ctx.workflows_dir) {
            let content = fs::read_to_string(wf_path).unwrap_or_default();
            let basename = Path::new(wf_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");

            // Only callers of _deploy-cloud-run.yaml.
            let is_caller = content.lines().any(|l| {
                let trimmed = l.trim_start();
                trimmed.starts_with("uses:")
                    && trimmed.contains("./.github/workflows/_deploy-cloud-run.yaml")
            });
            if !is_caller {
                continue;
            }

            let wf_rel = format!(".github/workflows/{}", basename);
            if gen_wfs.contains(&wf_rel) {
                gen_callers.push(basename.to_string());
                continue;
            }

            // Check for tools/deploy/ in trigger paths.
            let has_trigger = content.lines().any(|l| {
                let trimmed = l.trim_start();
                // extra_path_regex or extra-path-regex with tools/deploy/
                let lower = trimmed.to_lowercase();
                if (lower.starts_with("extra_path_regex:")
                    || lower.starts_with("extra-path-regex:"))
                    && trimmed.contains("tools/deploy/")
                {
                    return true;
                }
                // paths glob entry
                if trimmed.starts_with("- \"tools/deploy/")
                    || trimmed.starts_with("- 'tools/deploy/")
                {
                    return true;
                }
                false
            });

            if !has_trigger {
                missing_parts.push(basename.to_string());
            }
        }
    }

    if !gen_callers.is_empty() {
        // Check delivery declarations for Cloud Run units missing tools/deploy/.
        let build_files = delivery_declaring_files(&ctx.root);
        let mut decl_missing: Vec<String> = Vec::new();
        for bf in &build_files {
            let Ok(text) = fs::read_to_string(bf) else {
                continue;
            };
            let mut in_d = false;
            let mut nm = String::new();
            let mut cloudrun = false;
            let mut seq = false;
            for line in text.lines() {
                if line.starts_with("delivery(") {
                    in_d = true;
                    nm.clear();
                    cloudrun = false;
                    seq = false;
                    continue;
                }
                if in_d && line.starts_with(')') {
                    if cloudrun && !seq {
                        if !nm.is_empty() {
                            decl_missing.push(nm.clone());
                        }
                    }
                    in_d = false;
                    continue;
                }
                if in_d {
                    let trimmed = line.trim();
                    if nm.is_empty() {
                        if let Some(v) = extract_starlark_string(trimmed, "name") {
                            nm = v;
                        }
                    }
                    if let Some(v) = extract_starlark_string(trimmed, "kind") {
                        if v == "cloud-run" {
                            cloudrun = true;
                        }
                    }
                    if line.contains("\"tools/deploy/\"")
                        || line.contains("'tools/deploy/'")
                        || line.contains("tools/deploy/")
                    {
                        // More precise: check the line for the pattern
                        if line.contains("tools/deploy/") {
                            seq = true;
                        }
                    }
                }
            }
        }
        if !decl_missing.is_empty() {
            missing_parts.push(format!("delivery()(units:{})", decl_missing.join(",")));
        }
    }

    if missing_parts.is_empty() {
        ctx.emit_ok_uncounted(
            "gate",
            "_deploy-cloud-run.yaml callers",
            "trigger on tools/deploy/",
            "all callers",
            "every Cloud Run rollout workflow redeploys when the sequencer changes",
        );
    } else {
        ctx.emit_fail(
            "gate",
            &missing_parts.join(" "),
            "no tools/deploy/ trigger",
            "tools/deploy/",
            "tools/deploy/ is allowlisted out of the global-impact guard, so these rollout workflows would NOT redeploy when the candidate->smoke->promote sequencer changes",
            "add tools/deploy/ to the workflow's EXTRA_PATH_REGEX (graph-gated apps), or 'tools/deploy/**' to its push paths: (path-gated apps)",
        );
    }
}

// ---------------------------------------------------------------------------
// check_deploy_durable_base  (group "durable", lines 1910-2039)
// ---------------------------------------------------------------------------

pub fn check_deploy_durable_base(ctx: &Context) {
    if !Path::new(&ctx.workflows_dir).is_dir() {
        return;
    }

    let mut found_any = 0u32;

    for wf_path in &list_workflow_files(&ctx.workflows_dir) {
        let content = fs::read_to_string(wf_path).unwrap_or_default();

        // Match: `run: bazel run //tools/ci:deploy_affected`,
        //        `run: bazel run //tools/delivery/orchestrate`, or
        //        plain-rustc orchestrate (`rustc-build-orchestrate.sh` + `steps.orchestrate-bin.outputs.path`)
        let has_engine = content.lines().any(|l| {
            let trimmed = l.trim_start();
            if !trimmed.starts_with("run:") {
                return false;
            }
            let after_run = trimmed[4..].trim_start();
            after_run.starts_with("bazel run //tools/ci:deploy_affected")
                || after_run.starts_with("bazel run //tools/delivery/orchestrate")
        }) || (content
            .contains("tools/delivery/orchestrate/rustc-build-orchestrate.sh")
            && content.contains("steps.orchestrate-bin.outputs.path"));
        if !has_engine {
            continue;
        }

        found_any += 1;
        let basename = Path::new(wf_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        let wf_rel = format!(".github/workflows/{}", basename);

        // resolve_deploy_base presence (either via Bazel or via build-ci-tool)
        let has_resolver = uses_resolve_deploy_base(&content);

        // Parse concurrency groups (awk port).
        let mut groups: Vec<String> = Vec::new();
        {
            let mut in_c = false;
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed == "concurrency:" {
                    in_c = true;
                    continue;
                }
                if in_c {
                    if trimmed.starts_with("group:") {
                        let g = trimmed.strip_prefix("group:").unwrap().trim().to_string();
                        groups.push(g);
                        in_c = false;
                        continue;
                    }
                    // Another key at any indentation ends the concurrency block.
                    if trimmed
                        .chars()
                        .next()
                        .map_or(false, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                        && trimmed.contains(':')
                    {
                        in_c = false;
                    }
                }
            }
        }
        let group_count = groups.len();

        // sha-keyed check with multi-group awareness.
        let sha_keyed_group = if group_count > 1 {
            groups
                .iter()
                .filter(|g| !g.contains("delivery-${{ github.workflow }}"))
                .find(|g| g.contains("github.sha"))
                .cloned()
                .unwrap_or_default()
        } else {
            groups
                .iter()
                .find(|g| g.contains("github.sha"))
                .cloned()
                .unwrap_or_default()
        };

        let unserialized = group_count == 0;
        let sha_keyed = !sha_keyed_group.is_empty();

        // continue-on-error check
        let mut masked = false;
        let mut mask_where = String::new();

        let has_coe = content.lines().any(|l| {
            let trimmed = l.trim_start();
            trimmed.starts_with("continue-on-error:")
        });
        if has_coe {
            masked = true;
            mask_where = wf_rel.clone();
        }

        // Check if it calls _deploy-cloud-run.yaml
        let calls_deploy_cr = content.lines().any(|l| {
            let trimmed = l.trim_start();
            trimmed.starts_with("uses:")
                && trimmed.contains("./.github/workflows/_deploy-cloud-run.yaml")
        });
        if calls_deploy_cr {
            let callee = format!("{}/_deploy-cloud-run.yaml", ctx.workflows_dir);
            if Path::new(&callee).is_file() {
                let callee_content = fs::read_to_string(&callee).unwrap_or_default();
                let callee_coe = callee_content.lines().any(|l| {
                    let trimmed = l.trim_start();
                    trimmed.starts_with("continue-on-error:")
                });
                if callee_coe {
                    masked = true;
                    if mask_where.is_empty() {
                        mask_where = ".github/workflows/_deploy-cloud-run.yaml".to_string();
                    } else {
                        mask_where =
                            format!("{}, .github/workflows/_deploy-cloud-run.yaml", mask_where);
                    }
                }
            }
        }

        if has_resolver && !unserialized && !sha_keyed && !masked {
            ctx.emit_ok(
                "durable",
                &wf_rel,
                "durable base",
                "coalescing, unmasked",
                &format!(
                    "diffs from resolve_deploy_base's durable base; {} concurrency group(s) found, all coalescing (non-sha); no continue-on-error in the deploy chain to fake a success verdict",
                    group_count
                ),
            );
            continue;
        }

        if !has_resolver {
            ctx.emit_fail(
                "durable",
                &wf_rel,
                "event.before",
                "resolve_deploy_base",
                "runs the deploy-affected engine but never resolve_deploy_base \u{2014} BEFORE_REV traces back to github.event.before, which a run dropped by a coalescing concurrency group (#1311/#1335 eviction) can skip forever (#1351)",
                "add a step running //tools/ci:resolve_deploy_base before the gate step and feed BEFORE_REV: ${{ steps.<id>.outputs.base_sha || github.event.before }}",
            );
        }
        if unserialized {
            ctx.emit_fail(
                "durable",
                &wf_rel,
                "no group",
                "coalescing",
                "no concurrency group serializes this deploy lane \u{2014} two commits can deploy against the SAME live env + build Artifact Registry concurrently",
                "add a constant (non-sha) concurrency group, either at the workflow level or on each deploy-* job that calls _deploy-cloud-run.yaml (job-level concurrency does not work INSIDE that reusable workflow's own job -- put it on the calling job)",
            );
        } else if sha_keyed {
            ctx.emit_fail(
                "durable",
                &wf_rel,
                "sha-keyed",
                "coalescing",
                &format!(
                    "a concurrency group in this file keys on github.sha ('{}') \u{2014} that lets two commits deploy against the SAME live env + build Artifact Registry concurrently; sha-keying is the #1335 fix for GATING lanes (which CAN run in parallel), not this DEPLOY lane shape, which must serialize",
                    sha_keyed_group
                ),
                "key the group on a constant string instead (e.g. group: deploy-${{ inputs.app-name }}-${{ inputs.environment }}-${{ inputs.service-name }} on the calling job), and rely on //tools/ci:resolve_deploy_base for eviction-safety instead of per-commit isolation",
            );
        }
        if masked {
            ctx.emit_fail(
                "durable",
                &wf_rel,
                "continue-on-error",
                "no masking",
                &format!(
                    "continue-on-error in {} lets a failed deploy step still conclude the run success \u{2014} resolve_deploy_base would then adopt that FAILED commit as the durable base, silently skipping every real change since (a subtler #1351 that conformance would otherwise never catch)",
                    mask_where
                ),
                "remove continue-on-error from the push-triggered deploy chain (gate -> build -> deploy), including inside _deploy-cloud-run.yaml \u{2014} a masked failure there breaks the invariant the durable base depends on",
            );
        }
    }

    if found_any == 0 {
        ctx.emit_fail(
            "durable",
            ".github/workflows",
            "0 matched",
            ">=1",
            "no workflow invokes the affected engine (directly, or via //tools/delivery/orchestrate) \u{2014} the parser or the workflow layout changed",
            "confirm the generated .github/workflows/delivery-<app>.yaml files still run 'bazel run //tools/delivery/orchestrate'",
        );
    }
}

/// True when `content` resolves its durable base via `resolve_deploy_base`,
/// either directly with `bazel run //tools/ci:resolve_deploy_base` or by
/// building `resolve_deploy_base` via `./.github/actions/build-ci-tool` and
/// wiring that step's `outputs.path`.
fn uses_resolve_deploy_base(content: &str) -> bool {
    let lines: Vec<&str> = content.lines().collect();
    if lines.iter().any(|l| {
        let trimmed = l.trim_start();
        trimmed.starts_with("run:")
            && trimmed[4..]
                .trim_start()
                .starts_with("bazel run //tools/ci:resolve_deploy_base")
    }) {
        return true;
    }
    wires_build_ci_tool(content, "resolve_deploy_base")
}

/// True when `content` builds `tool` with `./.github/actions/build-ci-tool`
/// (a `tool: <tool>` input within four lines of the `uses:`) and some step
/// reads that build step's `steps.<id>.outputs.path`, so the built binary is
/// actually run rather than built and dropped.
pub(crate) fn wires_build_ci_tool(content: &str, tool: &str) -> bool {
    let lines: Vec<&str> = content.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if l.trim().trim_start_matches("- ") != "uses: ./.github/actions/build-ci-tool" {
            continue;
        }
        let built = lines[i + 1..]
            .iter()
            .take(4)
            .find_map(|n| n.trim().strip_prefix("tool: "))
            .map(str::trim);
        if built != Some(tool) {
            continue;
        }
        if let Some(id) = lines[..i]
            .iter()
            .rev()
            .take(4)
            .find_map(|n| n.trim().strip_prefix("id: "))
            .map(str::trim)
        {
            if content.contains(&format!("steps.{id}.outputs.path")) {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------------------
// check_release_hold_entries  (group "releasehold")
// ---------------------------------------------------------------------------

/// One `ENTRIES` line of release-hold.yaml: "<source> <component> <dev_job>".
struct HoldEntry {
    source: String,
    component: String,
    dev_job: String,
}

/// The `workflows: [..]` trigger list and the `ENTRIES: |` lines of
/// release-hold.yaml.
fn parse_release_hold(text: &str) -> (Vec<String>, Vec<HoldEntry>) {
    let mut watched = Vec::new();
    let mut entries = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if let Some(v) = t.strip_prefix("workflows:") {
            watched = v
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if t == "ENTRIES: |" {
            let indent = l.len() - l.trim_start().len();
            for e in &lines[i + 1..] {
                if e.trim().is_empty() || e.len() - e.trim_start().len() <= indent {
                    break;
                }
                let mut parts = e.trim().splitn(3, ' ');
                entries.push(HoldEntry {
                    source: parts.next().unwrap_or("").to_string(),
                    component: parts.next().unwrap_or("").to_string(),
                    dev_job: parts.next().unwrap_or("").trim().to_string(),
                });
            }
        }
    }
    (watched, entries)
}

/// A workflow's top-level `name:`, its job ids, and the DEV_JOB_NAME every
/// dev-soak gate in it reads.
fn workflow_shape(text: &str) -> (String, Vec<String>, Vec<String>) {
    let mut name = String::new();
    let mut jobs = Vec::new();
    let mut soak = Vec::new();
    let mut in_jobs = false;
    for l in text.lines() {
        if let Some(v) = l.strip_prefix("name:") {
            name = v.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
        }
        if !l.starts_with(' ') && !l.starts_with('#') && !l.trim().is_empty() {
            in_jobs = l.trim_end() == "jobs:";
            continue;
        }
        if in_jobs {
            if let Some(id) = l.strip_prefix("  ").and_then(|r| r.strip_suffix(':')) {
                if !id.starts_with(' ') && !id.starts_with('#') && !id.contains(' ') {
                    jobs.push(id.to_string());
                }
            }
        }
        if let Some(v) = l.trim().strip_prefix("DEV_JOB_NAME:") {
            soak.push(v.trim().trim_matches(|c| c == '"' || c == '\'').to_string());
        }
    }
    (name, jobs, soak)
}

/// release-hold.yaml holds a release PR while its component's development
/// deploy is red, but only for the entries it lists. An entry whose source,
/// job or trigger drifted from the generated delivery workflows never fires,
/// and a promoting unit with no entry can auto-merge its release PR while
/// development is red. This replaces the Go TestReleaseHoldWatchesTheGeneratedDevLanes.
pub fn check_release_hold_entries(ctx: &Context) {
    let hold_rel = ".github/workflows/release-hold.yaml";
    let Ok(hold) = fs::read_to_string(format!("{}/{}", ctx.root, hold_rel)) else {
        return;
    };
    let (watched, entries) = parse_release_hold(&hold);
    let fix = "keep release-hold.yaml's ENTRIES, its workflows: trigger and the generated delivery workflows in step";
    if entries.is_empty() {
        ctx.emit_fail(
            "releasehold",
            hold_rel,
            "no ENTRIES lines",
            "one \"<source> <component> <dev_job>\" line per promoting unit",
            "the parser or the file layout drifted, so no release PR is ever held",
            fix,
        );
        return;
    }

    let callee = fs::read_to_string(format!("{}/_deploy-cloud-run.yaml", ctx.workflows_dir))
        .map(|t| workflow_shape(&t).1)
        .unwrap_or_default();
    // name -> (job ids, dev-soak DEV_JOB_NAMEs)
    let mut by_name: Vec<(String, Vec<String>, Vec<String>)> = Vec::new();
    for wf in list_workflow_files(&ctx.workflows_dir) {
        let text = fs::read_to_string(&wf).unwrap_or_default();
        let (name, jobs, soak) = workflow_shape(&text);
        if !name.is_empty() {
            by_name.push((name, jobs, soak));
        }
    }

    let mut bad: Vec<String> = Vec::new();
    if callee.len() != 1 {
        bad.push(format!(
            "_deploy-cloud-run.yaml declares jobs {callee:?}; each dev_job assumes exactly one callee"
        ));
    }
    for e in &entries {
        let Some((caller, job)) = e.dev_job.split_once(" / ") else {
            bad.push(format!(
                "dev_job '{}' is not a \"<caller> / <callee>\" check-run name",
                e.dev_job
            ));
            continue;
        };
        if callee.len() == 1 && job != callee[0] {
            bad.push(format!(
                "dev_job '{}' names callee '{job}', but _deploy-cloud-run.yaml declares '{}'",
                e.dev_job, callee[0]
            ));
        }
        if !caller.starts_with(&format!("{}-", e.component)) {
            bad.push(format!(
                "dev_job '{}' is not a job of component '{}'",
                e.dev_job, e.component
            ));
        }
        match by_name.iter().find(|(n, _, _)| *n == e.source) {
            None => bad.push(format!(
                "entry source '{}' is no workflow's name, so the entry never runs",
                e.source
            )),
            Some((_, jobs, _)) if !jobs.iter().any(|j| j == caller) => bad.push(format!(
                "dev_job '{}' names caller job '{caller}', which '{}' does not declare: the lookup finds nothing and the release PR sails through unheld",
                e.dev_job, e.source
            )),
            _ => {}
        }
        if !watched.contains(&e.source) {
            bad.push(format!(
                "workflows: {watched:?} does not include '{}', so the trigger never fires for '{}'",
                e.source, e.component
            ));
        }
    }
    // Every dev-soak gate (a promoting unit) must have its entry.
    for (name, _, soak) in &by_name {
        for dev in soak {
            if !entries
                .iter()
                .any(|e| e.source == *name && e.dev_job == *dev)
            {
                bad.push(format!(
                    "'{name}' gates promotion on '{dev}' but release-hold.yaml has no entry for it: its release PR can auto-merge while development is red"
                ));
            }
        }
    }

    if bad.is_empty() {
        ctx.emit_ok(
            "releasehold",
            hold_rel,
            &format!("{} entries", entries.len()),
            "every entry fires; every dev-soak gate has an entry",
            "each entry's source, caller job, callee and trigger match the generated delivery workflows",
        );
    } else {
        ctx.emit_fail(
            "releasehold",
            hold_rel,
            &bad.join("; "),
            "every entry fires; every dev-soak gate has an entry",
            "a drifted entry never holds its release PR",
            fix,
        );
    }
}

// ---------------------------------------------------------------------------
// check_deleted_workflow_references  (group "delivery", lines 2214-2239)
// ---------------------------------------------------------------------------

pub fn check_deleted_workflow_references(ctx: &Context) {
    let docs_dir = format!("{}/docs", ctx.root);
    let mut md_files: Vec<String> = Vec::new();

    // Walk docs/ excluding archive/ and superpowers/.
    if Path::new(&docs_dir).is_dir() {
        walk_md_files(&docs_dir, &mut md_files, &ctx.root);
    }

    // Also check CONTRIBUTING.md and README.md.
    for name in &["CONTRIBUTING.md", "README.md"] {
        let p = format!("{}/{}", ctx.root, name);
        if Path::new(&p).is_file() {
            md_files.push(p);
        }
    }

    if md_files.is_empty() {
        return;
    }

    let mut bad: Vec<String> = Vec::new();
    for f in &md_files {
        let Ok(content) = fs::read_to_string(f) else {
            continue;
        };
        let f_rel = f.strip_prefix(&format!("{}/", ctx.root)).unwrap_or(f);
        for dw in DELIVERY_DELETED_WORKFLOWS {
            if content.contains(dw) {
                bad.push(format!("{}->{}", f_rel, dw));
            }
        }
    }

    if bad.is_empty() {
        ctx.emit_ok(
            "delivery",
            "docs + CONTRIBUTING",
            "no dead refs",
            "delivery-<app>.yaml",
            "no living document points at a workflow Phase 3 deleted",
        );
    } else {
        ctx.emit_fail(
            "delivery",
            &bad.join(" "),
            "deleted workflow",
            "delivery-<app>.yaml",
            "a living document names a workflow Phase 3 deleted -- a runbook telling someone to dispatch it is an instruction that cannot be followed",
            "point the doc at the unit's app workflow, .github/workflows/delivery-<app>.yaml (its workflow_dispatch takes a unit + an environment), or at the unit's break-glass 'bazel run' target",
        );
    }
}

/// Walk `dir` collecting .md files, excluding archive/ and superpowers/ subtrees.
fn walk_md_files(dir: &str, out: &mut Vec<String>, root: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut sorted: Vec<fs::DirEntry> = entries.filter_map(|e| e.ok()).collect();
    sorted.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    for entry in sorted {
        let name = match entry.file_name().into_string() {
            Ok(s) => s,
            Err(_) => continue,
        };
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if ft.is_dir() {
            // Exclude archive/ and superpowers/ relative to docs/.
            let rel = entry
                .path()
                .to_string_lossy()
                .strip_prefix(&format!("{}/docs/", root))
                .unwrap_or("")
                .to_string();
            if rel == "archive"
                || rel.starts_with("archive/")
                || rel == "superpowers"
                || rel.starts_with("superpowers/")
            {
                continue;
            }
            walk_md_files(&entry.path().to_string_lossy(), out, root);
        } else if ft.is_file() && name.ends_with(".md") {
            if let Some(p) = entry.path().to_str() {
                out.push(p.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{check_deploy_durable_base, check_release_hold_entries, matches_side_effect};
    use crate::Context;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn tmp_root(tag: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "conformance-delivery-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".github/workflows")).unwrap();
        dir
    }

    #[test]
    fn durable_base_accepts_bazel_and_build_ci_tool_and_rejects_missing_resolver() {
        let bazel_root = tmp_root("bazel");
        fs::write(
            bazel_root.join(".github/workflows/delivery-a.yaml"),
            "\
concurrency:
  group: delivery-a
jobs:
  orchestrate:
    steps:
      - name: Resolve durable base
        run: bazel run //tools/ci:resolve_deploy_base
      - name: Orchestrate
        run: bazel run //tools/delivery/orchestrate -- --out delivery-manifest.json
",
        )
        .unwrap();
        let ctx = Context::for_root(&bazel_root.to_string_lossy());
        check_deploy_durable_base(&ctx);
        assert_eq!(ctx.ok_count.get(), 1);
        assert_eq!(ctx.fail_count.get(), 0);
        let _ = fs::remove_dir_all(&bazel_root);

        let tool_root = tmp_root("build-ci-tool");
        fs::write(
            tool_root.join(".github/workflows/delivery-b.yaml"),
            "\
concurrency:
  group: delivery-b
jobs:
  orchestrate:
    steps:
      - name: Build resolver
        id: resolve-deploy-base-bin
        uses: ./.github/actions/build-ci-tool
        with:
          tool: resolve_deploy_base
      - name: Resolve durable base
        env:
          RESOLVE_DEPLOY_BASE_BIN: ${{ steps.resolve-deploy-base-bin.outputs.path }}
        run: \"$RESOLVE_DEPLOY_BASE_BIN\"
      - name: Orchestrate
        run: bazel run //tools/delivery/orchestrate -- --out delivery-manifest.json
",
        )
        .unwrap();
        let ctx = Context::for_root(&tool_root.to_string_lossy());
        check_deploy_durable_base(&ctx);
        assert_eq!(ctx.ok_count.get(), 1);
        assert_eq!(ctx.fail_count.get(), 0);
        let _ = fs::remove_dir_all(&tool_root);

        let missing_root = tmp_root("missing");
        fs::write(
            missing_root.join(".github/workflows/delivery-c.yaml"),
            "\
concurrency:
  group: delivery-c
jobs:
  orchestrate:
    steps:
      - name: Orchestrate
        run: bazel run //tools/delivery/orchestrate -- --out delivery-manifest.json
",
        )
        .unwrap();
        let ctx = Context::for_root(&missing_root.to_string_lossy());
        check_deploy_durable_base(&ctx);
        assert_eq!(ctx.fail_count.get(), 1);
        let _ = fs::remove_dir_all(&missing_root);

        let rustc_root = tmp_root("rustc-orchestrate");
        fs::write(
            rustc_root.join(".github/workflows/delivery-d.yaml"),
            "\
concurrency:
  group: delivery-d
jobs:
  orchestrate:
    steps:
      - name: Build resolver
        id: resolve-deploy-base-bin
        uses: ./.github/actions/build-ci-tool
        with:
          tool: resolve_deploy_base
      - name: Resolve durable base
        env:
          RESOLVE_DEPLOY_BASE_BIN: ${{ steps.resolve-deploy-base-bin.outputs.path }}
        run: \"$RESOLVE_DEPLOY_BASE_BIN\"
      - name: Build orchestrate (rustc, no Bazel)
        id: orchestrate-bin
        run: |
          bash tools/delivery/orchestrate/rustc-build-orchestrate.sh \"$RUNNER_TEMP/orchestrate\" -O
      - name: Orchestrate
        env:
          ORCHESTRATE_BIN: ${{ steps.orchestrate-bin.outputs.path }}
        run: \"$ORCHESTRATE_BIN\" --out delivery-manifest.json
",
        )
        .unwrap();
        let ctx = Context::for_root(&rustc_root.to_string_lossy());
        check_deploy_durable_base(&ctx);
        assert_eq!(ctx.ok_count.get(), 1);
        assert_eq!(ctx.fail_count.get(), 0);
        let _ = fs::remove_dir_all(&rustc_root);
    }

    #[test]
    fn side_effect_matcher_distinguishes_up_verb_from_update() {
        assert!(!matches_side_effect(
            "bazel run //tools/model-prices:update -- --markdown-out \"$table\""
        ));
        assert!(!matches_side_effect(
            "bazel run //tools/model-prices:update"
        ));
        assert!(!matches_side_effect("bazel run //tools/foo:upload"));
        assert!(!matches_side_effect(
            "bazel run //tools/foo:upload -- --dry-run"
        ));

        assert!(matches_side_effect(
            "bazel run //infrastructure/pulumi/platform/dev-local:up"
        ));
        assert!(matches_side_effect("bazel run //apps/foo:up -- --yes"));
        assert!(matches_side_effect("bazel run //apps/foo:deploy"));
        assert!(matches_side_effect("bazel run //apps/foo:deploy-prod"));
        assert!(matches_side_effect("bazel run //apps/foo:deployProd"));
        assert!(matches_side_effect("bazel run //apps/foo:deploy2"));
        assert!(matches_side_effect("bazel run //apps/foo:apply "));
        assert!(matches_side_effect("bazel run //apps/foo:applyProd"));
        assert!(matches_side_effect("bazel run //apps/foo:updateProd"));
        assert!(matches_side_effect("bazel run //apps/foo:upload2"));
        assert!(matches_side_effect(
            "bazel run //tools/model-prices:update && bazel run //apps/foo:up"
        ));
    }

    #[test]
    fn side_effect_matcher_counts_guarded_up_as_an_apply() {
        // The Sentry and Zitadel applies run `pulumi up` only through
        // guarded-up, so their run blocks have no `pulumi up` text of their own.
        assert!(matches_side_effect(
            r#""$guarded_up" "zitadel-apps ${DEPLOY_ENV}" ${allow[@]+"${allow[@]}"}"#
        ));
        assert!(matches_side_effect(
            r#"rustc --edition 2021 -O tools/pulumi/src/bin/guarded_up.rs -o "${RUNNER_TEMP}/guarded-up""#
        ));
        assert!(!matches_side_effect("pulumi preview --diff"));
    }

    const DEPLOY: &str =
        "name: deploy\non:\n  workflow_call: {}\njobs:\n  deploy:\n    runs-on: x\n";
    const DELIVERY: &str = "\
name: delivery-a
on:
  push: {}
jobs:
  orchestrate:
    runs-on: x
  a-api-development:
    uses: ./.github/workflows/_deploy-cloud-run.yaml
  a-api-require-dev-soak:
    steps:
      - env:
          DEV_JOB_NAME: a-api-development / deploy
        run: true
";

    fn hold(watched: &str, entries: &str) -> String {
        format!(
            "name: release-hold\non:\n  workflow_run:\n    workflows: [{watched}]\njobs:\n  hold:\n    steps:\n      - env:\n          ENTRIES: |\n{entries}        run: true\n"
        )
    }

    fn run_hold(tag: &str, release_hold: &str, delivery: &str) -> (u32, u32) {
        let root = tmp_root(tag);
        let wf = root.join(".github/workflows");
        fs::write(wf.join("_deploy-cloud-run.yaml"), DEPLOY).unwrap();
        fs::write(wf.join("delivery-a.yaml"), delivery).unwrap();
        fs::write(wf.join("release-hold.yaml"), release_hold).unwrap();
        let ctx = Context::for_root(&root.to_string_lossy());
        check_release_hold_entries(&ctx);
        let r = (ctx.ok_count.get(), ctx.fail_count.get());
        let _ = fs::remove_dir_all(&root);
        r
    }

    #[test]
    fn release_hold_accepts_entries_matching_the_generated_lanes() {
        let h = hold(
            "delivery-a",
            "            delivery-a a-api a-api-development / deploy\n",
        );
        assert_eq!(run_hold("hold-ok", &h, DELIVERY), (1, 0));
    }

    #[test]
    fn release_hold_rejects_drift() {
        let line = "            delivery-a a-api a-api-development / deploy\n";
        // Trigger does not watch the source.
        assert_eq!(
            run_hold("hold-trigger", &hold("other", line), DELIVERY),
            (0, 1)
        );
        // Source is no workflow's name.
        let h = hold(
            "delivery-b",
            "            delivery-b a-api a-api-development / deploy\n",
        );
        assert_eq!(run_hold("hold-source", &h, DELIVERY), (0, 1));
        // Caller job the workflow does not declare.
        let h = hold(
            "delivery-a",
            "            delivery-a a-api a-api-dev / deploy\n",
        );
        assert_eq!(run_hold("hold-caller", &h, DELIVERY), (0, 1));
        // Wrong callee.
        let h = hold(
            "delivery-a",
            "            delivery-a a-api a-api-development / rollout\n",
        );
        assert_eq!(run_hold("hold-callee", &h, DELIVERY), (0, 1));
        // Component does not own the job.
        let h = hold(
            "delivery-a",
            "            delivery-a a-web a-api-development / deploy\n",
        );
        assert_eq!(run_hold("hold-component", &h, DELIVERY), (0, 1));
        // No entries at all.
        assert_eq!(
            run_hold("hold-empty", &hold("delivery-a", ""), DELIVERY),
            (0, 1)
        );
    }

    #[test]
    fn release_hold_rejects_a_dev_soak_gate_without_an_entry() {
        let delivery = format!(
            "{DELIVERY}  a-web-development:\n    uses: ./.github/workflows/_deploy-cloud-run.yaml\n  a-web-require-dev-soak:\n    steps:\n      - env:\n          DEV_JOB_NAME: a-web-development / deploy\n        run: true\n"
        );
        let h = hold(
            "delivery-a",
            "            delivery-a a-api a-api-development / deploy\n",
        );
        assert_eq!(run_hold("hold-uncovered", &h, &delivery), (0, 1));
        let h = hold(
            "delivery-a",
            "            delivery-a a-api a-api-development / deploy\n            delivery-a a-web a-web-development / deploy\n",
        );
        assert_eq!(run_hold("hold-covered", &h, &delivery), (1, 0));
    }
}
