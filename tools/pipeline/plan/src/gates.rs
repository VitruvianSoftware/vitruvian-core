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

//! The fast gates (docs-only, global impact), the persona/operation
//! classifier and the file-to-package resolver: gates.go, classifier.go and
//! packages.go. The regular expressions are spelled out as the prefix,
//! suffix and exact-name checks they amount to (Go's `$` is end of text).

use std::collections::BTreeSet;
use std::fs;

use unitfile::gocompat::path;

use crate::{Operation, Persona};

const DOCS_PREFIXES: &[&str] = &[
    "docs/",
    "gitops/",
    ".agents/agents/",
    ".agents/skills/",
    ".agents/rules/",
    "devx/docs/",
    "apps/cli/vitruvian-devx/docs/",
];
const DOCS_SUFFIXES: &[&str] = &[".md", ".png", ".jpg", ".jpeg", ".svg", ".txt"];
const DOCS_NAMES: &[&str] = &["catalog-info.yaml", "OWNERS", "CODEOWNERS"];

const GLOBAL_FILES: &[&str] = &[
    "MODULE.bazel",
    "MODULE.bazel.lock",
    ".bazelrc",
    ".bazelversion",
    "BUILD",
    "BUILD.bazel",
    "gazelle_python.yaml",
];

pub const INERT_TOOLS: &[&str] = &[
    "adb-connect/",
    "agent-app/",
    "agent-guard/",
    "agent-roster/",
    "antigravity-telemetry/",
    "argocd-admin-password/",
    "bazel-cache/",
    "boundaries/",
    "charts/",
    "ci/",
    "ci-preflight/",
    "ci-runner/",
    "claude-cli-pin/",
    "cloud-bootstrap/",
    "cluster/",
    "conformance/",
    "copybara/",
    "delivery/",
    "deploy/",
    "design-sync/",
    "desktop-package/",
    "doctor/",
    "format/",
    "gcp-cloudrun/",
    "gcp-secrets/",
    "gcp-token/",
    "git/",
    "githooks/",
    "github-app-key/",
    "github-security/",
    "gitops/",
    "harness2/",
    "initializer/",
    "landed/",
    "license/",
    "lint/",
    "lint-naming/",
    "merge-queue-stats/",
    "model-prices/",
    "npm-publish-audit/",
    "npm-trusted-publisher/",
    "ops/",
    "osv-scan/",
    "owners/",
    "pipeline/",
    "pipeline-status/",
    "platform-e2e/",
    "preview/",
    "pulumi/",
    "registry-trust/",
    "release/",
    "release-scope/",
    "rotate-buildbuddy-key/",
    "saas-cli/",
    "scripts/",
    "sdk-codegen/",
    "secret-scan/",
    "shell-compat/",
    "sync-downloads/",
    "sync-env-secrets/",
    "sync-site-tools/",
    "techdocs/",
    "watch-pr/",
    "worktree/",
];

fn is_docs_file(f: &str) -> bool {
    DOCS_PREFIXES.iter().any(|p| f.starts_with(p))
        || DOCS_SUFFIXES.iter().any(|s| f.ends_with(s))
        || DOCS_NAMES
            .iter()
            .any(|n| f == *n || f.ends_with(&format!("/{n}")))
}

/// Whether every file in the changeset is docs/gitops/markdown/inert
/// assets/metadata. An empty changeset is not.
pub fn is_docs_only(files: &[String]) -> bool {
    !files.is_empty() && files.iter().all(|f| is_docs_file(f))
}

/// Single files directly under `tools/` that are inert.
const INERT_TOOL_FILES: &[&str] = &["repin"];

fn is_inert_tool(f: &str) -> bool {
    let Some(rest) = f.strip_prefix("tools/") else {
        return false;
    };
    INERT_TOOL_FILES.contains(&rest) || INERT_TOOLS.iter().any(|d| rest.starts_with(d))
}

/// Every `tools/` path the planner treats as inert: each directory with a
/// trailing slash (`tools/agent-app/`) and each single file (`tools/repin`).
/// The other CI gates (//tools/ci affected_targets, deploy_affected and the
/// macos_paths filter) read this list instead of keeping their own copies.
pub fn inert_tool_paths() -> Vec<String> {
    INERT_TOOLS
        .iter()
        .chain(INERT_TOOL_FILES)
        .map(|p| format!("tools/{p}"))
        .collect()
}

/// A toolchain kept in a package of its own, so a change to it reaches only
/// the packages that use its rules instead of every unit. A toolchain in the
/// shared `tools/toolchains` package is not one: it may reach anything.
struct ScopedToolchain {
    /// What the sweep reason calls it.
    name: &'static str,
    /// Its package, with a trailing slash.
    dir: &'static str,
    /// The name of the repository its rules load from. A BUILD file that
    /// names it compiles with this toolchain. It is matched as plain text, so
    /// every spelling of the label counts (`@rules_kotlin//`,
    /// `@@rules_kotlin+//`, `@io_bazel_rules_kotlin//`), and so does a
    /// mention in a comment: a wrong match runs more, never less.
    repo: &'static str,
}

/// Each package is registered in MODULE.bazel (`register_toolchains`) once it
/// declares a toolchain.
const SCOPED_TOOLCHAINS: &[ScopedToolchain] = &[ScopedToolchain {
    name: "Kotlin",
    dir: "tools/toolchains/kotlin/",
    repo: "rules_kotlin",
}];

/// A changed path without a leading `./` or `/`.
fn clean_path(f: &str) -> &str {
    let f = f.strip_prefix("./").unwrap_or(f);
    f.strip_prefix('/').unwrap_or(f)
}

/// Each scoped toolchain's package (with a trailing slash) and the name of
/// the repository its rules load from, for the other CI gates.
pub fn scoped_toolchain_dirs() -> Vec<(&'static str, &'static str)> {
    SCOPED_TOOLCHAINS.iter().map(|t| (t.dir, t.repo)).collect()
}

fn scoped_toolchain(f: &str) -> Option<&'static ScopedToolchain> {
    let f = clean_path(f);
    SCOPED_TOOLCHAINS.iter().find(|t| f.starts_with(t.dir))
}

/// Whether any file touches root toolchains or global build configs, and
/// why.
pub fn check_global_impact(files: &[String]) -> (bool, String) {
    for f in files {
        let f = clean_path(f);
        if GLOBAL_FILES.contains(&f) {
            return (true, format!("root build/toolchain config changed: {f}"));
        }
        if scoped_toolchain(f).is_some() {
            // Its users are found by scoped_toolchain_packages.
            continue;
        }
        if f.starts_with("tools/") && !is_inert_tool(f) {
            return (true, format!("core toolchain directory changed: {f}"));
        }
    }
    (false, String::new())
}

const FRONTEND_PREFIXES: &[&str] = &[
    "packages/design-system/web/",
    "apps/suites/vitruvian-tabs/web/",
    "apps/suites/vitruvian-tabs/extension/",
    "backstage/packages/app/",
    "apps/web/backstage/packages/app/",
];

const BACKEND_PREFIXES: &[&str] = &[
    "apps/suites/vitruvian-tabs/api/",
    "apps/suites/vitruvian-tabs/cli/",
    "devx/",
    "apps/cli/vitruvian-devx/",
    "homelab/",
    "apps/cli/vitruvian-homelab/",
    "vitruvian-slack-mcp/",
    "apps/mcp/vitruvian-slack-mcp/",
    "oauth-user-inspector/",
    "apps/web/oauth-user-inspector/",
    "backstage/packages/backend/",
    "apps/web/backstage/packages/backend/",
];

const INFRA_PREFIXES: &[&str] = &[
    "infrastructure/",
    "packages/pulumi/",
    "pulumi/",
    "tools/pulumi/",
    "tools/cloud-bootstrap/",
];

/// Maps the changed files to a persona and an operation.
pub fn classify_persona_and_operation(
    files: &[String],
    is_docs_only: bool,
    is_global_impact: bool,
) -> (Persona, Operation) {
    if is_docs_only {
        return (Persona::DocsAuthor, Operation::DocsOnly);
    }
    if is_global_impact {
        return (Persona::PlatformAdmin, Operation::GlobalConfig);
    }
    let (mut frontend, mut backend, mut infra, mut migration, mut dep_update, mut platform) =
        (false, false, false, false, false, false);
    for f in files {
        let clean = f.strip_prefix("./").unwrap_or(f);
        let clean = clean.strip_prefix('/').unwrap_or(clean);
        let ext = path::ext(clean);
        if clean.contains("/migrations/")
            || clean.ends_with(".sql")
            || clean.contains("prisma/schema.prisma")
        {
            migration = true;
        }
        if matches!(
            clean,
            "pnpm-lock.yaml" | "go.mod" | "go.sum" | "requirements.txt" | "MODULE.bazel.lock"
        ) {
            dep_update = true;
        }
        if INFRA_PREFIXES.iter().any(|p| clean.starts_with(p))
            || clean.contains("/infra/")
            || ext == ".bu"
            || ext == ".tf"
        {
            infra = true;
        } else if FRONTEND_PREFIXES.iter().any(|p| clean.starts_with(p))
            || matches!(ext, ".tsx" | ".jsx" | ".css" | ".scss")
        {
            frontend = true;
        } else if clean.starts_with("tools/") || clean.starts_with(".github/") {
            platform = true;
        } else if BACKEND_PREFIXES.iter().any(|p| clean.starts_with(p))
            || matches!(ext, ".go" | ".py" | ".rs")
        {
            backend = true;
        }
    }
    let count = [frontend, backend, infra, platform]
        .iter()
        .filter(|b| **b)
        .count();
    let persona = if count > 1 {
        Persona::FullStackDev
    } else if frontend {
        Persona::FrontendDev
    } else if backend {
        Persona::BackendDev
    } else if infra {
        Persona::InfraEng
    } else if platform {
        Persona::PlatformAdmin
    } else {
        Persona::BackendDev
    };
    let operation = if migration {
        Operation::DatabaseMigration
    } else if dep_update {
        Operation::DepUpdate
    } else if count > 1 {
        Operation::MultiDiscipline
    } else if frontend {
        Operation::UiFeature
    } else if backend {
        Operation::BackendApi
    } else if infra {
        Operation::InfraProvision
    } else {
        Operation::BackendApi
    };
    (persona, operation)
}

fn file_exists(p: &str) -> bool {
    fs::metadata(p).map(|m| !m.is_dir()).unwrap_or(false)
}

/// Root files that npm builds read. They belong to the root package, and so
/// does the pnpm store (`//:.aspect_rules_js/...`) that every
/// `node_modules` link in the repo points into, so the tests that depend on
/// the root package are exactly the npm consumers: far fewer than a full
/// sweep. The directory walk below never reaches the root package, which is
/// why a change to one of these used to run no tests at all.
const ROOT_NPM_FILES: &[&str] = &[
    "package.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    ".npmrc",
];

/// The packages of the other pnpm locks MODULE.bazel translates with the
/// root `.npmrc`. Each lock's store lives in its own package, so a change to
/// `.npmrc` reaches that lock's consumers through it, not through the root.
fn npmrc_lock_packages(repo_root: &str) -> Vec<String> {
    let Ok(module) = fs::read_to_string(path::join(&[repo_root, "MODULE.bazel"])) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for call in module.split("npm_translate_lock(").skip(1) {
        let call = call.split("\n)").next().unwrap_or(call);
        let mut npmrc = "";
        let mut lock = "";
        for line in call.lines() {
            let line = line.trim().trim_end_matches(',');
            if let Some(v) = line.strip_prefix("npmrc = ") {
                npmrc = v.trim_matches('"');
            } else if let Some(v) = line.strip_prefix("pnpm_lock = ") {
                lock = v.trim_matches('"');
            }
        }
        if npmrc != "//:.npmrc" {
            continue;
        }
        if let Some((pkg, _)) = lock.strip_prefix("//").and_then(|l| l.split_once(':')) {
            if !pkg.is_empty() {
                out.push(format!("//{pkg}:all"));
            }
        }
    }
    out
}

/// Maps repository-relative changed files to their enclosing Bazel
/// packages ("//dir:all"), sorted.
pub fn resolve_packages(repo_root: &str, files: &[String]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for rel in files {
        let clean = rel.strip_prefix("./").unwrap_or(rel);
        let clean = clean.strip_prefix('/').unwrap_or(clean);
        if clean.is_empty() {
            continue;
        }
        // A scoped toolchain's own package is left out: its users come from
        // scoped_toolchain_packages. No test depends on a toolchain in the
        // graph bazel query sees, and a dependency map does not know a
        // package that held no targets at the diff base, so naming it would
        // only push the plan off the map onto the broader live rule.
        if scoped_toolchain(clean).is_some() {
            continue;
        }
        // The root package. A changed root BUILD file never gets here (it is
        // global); an unchanged one can, pulled in by a widening because it
        // names a lockfile's hub (pnpm's npm_link_all_packages).
        if clean == "BUILD" || clean == "BUILD.bazel" {
            set.insert("//:all".to_string());
            continue;
        }
        if ROOT_NPM_FILES.contains(&clean) {
            set.insert("//:all".to_string());
            if clean == ".npmrc" {
                set.extend(npmrc_lock_packages(repo_root));
            }
            continue;
        }
        let mut dir = path::dir(clean);
        while dir != "." && dir != "/" && !dir.is_empty() {
            let build = path::join(&[repo_root, &dir, "BUILD"]);
            let build_bazel = path::join(&[repo_root, &dir, "BUILD.bazel"]);
            if file_exists(&build) || file_exists(&build_bazel) {
                set.insert(format!("//{dir}:all"));
                break;
            }
            let parent = path::dir(&dir);
            if parent == dir {
                break;
            }
            dir = parent;
        }
    }
    set.into_iter().collect()
}

/// The packages a change to a scoped toolchain reaches: every package whose
/// BUILD file loads the toolchain's rules, sorted. Err is the reason to run
/// everything instead: no package loads them (the scan must not conclude
/// "nothing"), a `.bzl` file wraps them (its users cannot be told apart), or
/// a file could not be read.
pub fn scoped_toolchain_packages(repo_root: &str, files: &[String]) -> Result<Vec<String>, String> {
    let mut out = BTreeSet::new();
    let mut seen: Vec<&str> = Vec::new();
    for f in files {
        let f = clean_path(f);
        let Some(t) = scoped_toolchain(f) else {
            continue;
        };
        if seen.contains(&t.name) {
            continue;
        }
        seen.push(t.name);
        let mut scan = RulesScan {
            toolchain_dir: t.dir.trim_end_matches('/').to_string(),
            repo: t.repo,
            packages: BTreeSet::new(),
            wrappers: Vec::new(),
            errs: Vec::new(),
        };
        scan.walk(repo_root, "", true);
        let why = |what: String| format!("{} toolchain changed ({f}) and {what}", t.name);
        if let Some(e) = scan.errs.first() {
            return Err(why(format!("{e}, so its users cannot be listed")));
        }
        if let Some(w) = scan.wrappers.first() {
            return Err(why(format!(
                "{w} wraps {}, so its users cannot be told apart",
                t.repo
            )));
        }
        if scan.packages.is_empty() {
            return Err(why(format!("no package loads {}", t.repo)));
        }
        out.extend(scan.packages);
    }
    Ok(out.into_iter().collect())
}

/// One walk of the repository for the files that load a toolchain's rules,
/// skipping what unitfile::discover skips.
struct RulesScan {
    toolchain_dir: String,
    repo: &'static str,
    packages: BTreeSet<String>,
    wrappers: Vec<String>,
    errs: Vec<String>,
}

impl RulesScan {
    fn walk(&mut self, p: &str, rel: &str, is_dir: bool) {
        let name = path::base(p);
        if !is_dir {
            self.visit(p, rel, &name);
            return;
        }
        if name == ".git" || name == "node_modules" || name == ".claude" {
            return;
        }
        // Bazel's output links at the top of the workspace.
        if name.starts_with("bazel-") && !rel.contains('/') && !rel.is_empty() {
            return;
        }
        let rd = match fs::read_dir(p) {
            Ok(rd) => rd,
            Err(e) => {
                self.errs.push(format!(
                    "cannot read {}: {e}",
                    if rel.is_empty() { "." } else { rel }
                ));
                return;
            }
        };
        let mut names: Vec<String> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for n in names {
            let child = path::join(&[p, &n]);
            let child_rel = if rel.is_empty() {
                n.clone()
            } else {
                format!("{rel}/{n}")
            };
            if let Ok(m) = fs::symlink_metadata(&child) {
                self.walk(&child, &child_rel, m.is_dir());
            }
        }
    }

    fn visit(&mut self, p: &str, rel: &str, name: &str) {
        let is_build = name == "BUILD" || name == "BUILD.bazel";
        if !is_build && !name.ends_with(".bzl") {
            return;
        }
        let content = match fs::read_to_string(p) {
            Ok(c) => c,
            Err(e) => {
                self.errs.push(format!("cannot read {rel}: {e}"));
                return;
            }
        };
        if !content.contains(self.repo) {
            return;
        }
        if !is_build {
            // A macro anywhere, the toolchain's own package included.
            self.wrappers.push(rel.to_string());
            return;
        }
        let dir = path::dir(rel);
        if dir == self.toolchain_dir {
            // The toolchain itself, not a user of it.
            return;
        }
        let pkg = if dir == "." { "" } else { dir.as_str() };
        self.packages.insert(format!("//{pkg}:all"));
    }
}
