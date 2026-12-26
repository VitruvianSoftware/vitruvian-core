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
const DOCS_SUFFIXES: &[&str] = &[".md", ".png", ".jpg", ".jpeg", ".svg"];
const DOCS_NAMES: &[&str] = &["catalog-info.yaml", "OWNERS", "OWNERS.yaml", "CODEOWNERS"];

const GLOBAL_FILES: &[&str] = &[
    "MODULE.bazel",
    "MODULE.bazel.lock",
    ".bazelrc",
    ".bazelversion",
    "BUILD",
    "BUILD.bazel",
    "gazelle_python.yaml",
    "REPO.bazel",
    ".bazelignore",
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

/// Whether a file is a pip lock: `requirements*.txt`, or a `.txt` file in a
/// `requirements/` directory (`requirements/all.txt`, which MODULE.bazel's
/// pip.parse reads). It ends in `.txt` but is a lockfile, never docs.
pub fn is_pip_lock(f: &str) -> bool {
    let f = clean_path(f);
    let mut parts = f.rsplit('/');
    let name = parts.next().unwrap_or(f);
    name.ends_with(".txt")
        && (name.starts_with("requirements") || parts.next() == Some("requirements"))
}

/// Whether a file is a license text (`OFL.txt`, `LICENSE-GPL3.txt`). Outside
/// DOCS_PREFIXES these are the only `.txt` files that are docs: any other may
/// be data a build, test or tool reads (#7190).
fn is_license_text(f: &str) -> bool {
    let name = f.rsplit('/').next().unwrap_or(f);
    name.ends_with(".txt") && (name.starts_with("OFL") || name.starts_with("LICENSE"))
}

fn is_docs_file(f: &str) -> bool {
    if is_pip_lock(f) {
        return false;
    }
    DOCS_PREFIXES.iter().any(|p| f.starts_with(p))
        || DOCS_SUFFIXES.iter().any(|s| f.ends_with(s))
        || is_license_text(f)
        || DOCS_NAMES
            .iter()
            .any(|n| f == *n || f.ends_with(&format!("/{n}")))
}

/// Whether every file in the changeset is docs/gitops/markdown/inert
/// assets/metadata. An empty changeset is not.
pub fn is_docs_only(files: &[String]) -> bool {
    !files.is_empty() && files.iter().all(|f| is_docs_file(f))
}

/// The docs files check_global_impact skips under `tools/`: Markdown and the
/// DOCS_NAMES metadata files only. Not a `.txt` or the other docs suffixes
/// (`.png`, `.svg`, ...): one of those in a global directory may be a data
/// file a toolchain reads, and an unknown file there stays global.
fn is_global_exempt_doc(f: &str) -> bool {
    f.ends_with(".md")
        || DOCS_NAMES
            .iter()
            .any(|n| f == *n || f.ends_with(&format!("/{n}")))
}

/// Single files directly under `tools/` that are inert.
const INERT_TOOL_FILES: &[&str] = &["repin"];

fn is_inert_tool(f: &str) -> bool {
    let Some(rest) = f.strip_prefix("tools/") else {
        return false;
    };
    INERT_TOOL_FILES.contains(&rest) || INERT_TOOLS.iter().any(|d| rest.starts_with(d))
}

/// `tools/` entries whose effect the Bazel dependency graph sees: what they
/// change reaches exactly the tests that depend on their packages, so a
/// change to one goes through the normal rdeps path instead of running every
/// unit. A directory has a trailing slash; anything else is one file directly
/// under `tools/`. Two kinds of change in them still reach everything: a
/// `.bzl` file (the rdeps query does not follow load edges) and a BUILD file
/// that declares a toolchain or a platform (toolchain resolution is in no
/// dependency edge). A `tools/` path listed nowhere is global: unknown means
/// everything.
pub const GRAPH_SCOPED_TOOLS: &[&str] = &[
    "BUILD",
    "src/",
    "package.json",
    "agent-plugins/",
    "apple-signing/",
    "colab/",
    "crates/",
    "devtool/",
    "dupcheck/",
    "gomod/",
    "maven/",
    "packages-index/",
    "pagerduty/",
    "pnpm/",
    "remote/",
    "sentry/",
];

/// Paths inside a graph-scoped entry that still reach everything:
/// `crates/hub` is the Cargo workspace behind the `@crates` hub, which no
/// BUILD file in it describes.
const GLOBAL_IN_GRAPH_SCOPED: &[&str] = &["crates/hub/"];

/// Files directly under `tools/` that wrap how Bazel itself is started
/// (`tools/bazel`, the Bazelisk wrapper). A change to one is not global:
/// every CI bazel call on Linux already runs it, and ci.yaml's macos-build
/// job runs on macOS for a `tools/bazel` change (it is in
/// //tools/ci:macos_paths' FIXED_TOOLS_ENTRIES). It still maps to its package
/// (`//tools`) like any file, so the tests that use it as data (the
/// wrapper's own test) are the units rdeps selects.
pub const RUNTIME_WRAPPERS: &[&str] = &["bazel"];

fn is_runtime_wrapper(f: &str) -> bool {
    clean_path(f)
        .strip_prefix("tools/")
        .is_some_and(|rest| RUNTIME_WRAPPERS.contains(&rest))
}

fn is_graph_scoped_tool(rest: &str) -> bool {
    !GLOBAL_IN_GRAPH_SCOPED.iter().any(|g| rest.starts_with(g))
        && GRAPH_SCOPED_TOOLS.iter().any(|e| {
            if e.ends_with('/') {
                rest.starts_with(e)
            } else {
                rest == *e
            }
        })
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
/// why, from the paths alone. Whether a BUILD file in a graph-scoped tools/
/// package declares a toolchain or platform takes its content, which this
/// does not read, so here such a file reaches everything: the safe answer.
/// check_global_impact_in reads it.
pub fn check_global_impact(files: &[String]) -> (bool, String) {
    check_global_impact_with(files, &|_| None)
}

/// check_global_impact, reading the BUILD files of graph-scoped tools/
/// packages (and the main-repository .bzl files they load) from the checkout
/// at `repo_root`: the revision being planned.
pub fn check_global_impact_in(repo_root: &str, files: &[String]) -> (bool, String) {
    check_global_impact_with(files, &|p| {
        fs::read_to_string(path::join(&[repo_root, p])).ok()
    })
}

/// check_global_impact with `read`, which returns a repository file's
/// content (path relative to the root) at the revision being planned, or
/// None when it cannot be read. A file that cannot be read reaches
/// everything.
///
/// The `tools/` classes, in order: an inert tool, a runtime wrapper or a docs
/// file (Markdown or a DOCS_NAMES file) reaches nothing global; a graph-scoped entry reaches what the rdeps
/// query finds, unless it is a `.bzl` file or a BUILD file that declares a
/// toolchain or platform; anything else under `tools/` reaches everything.
pub fn check_global_impact_with(
    files: &[String],
    read: &dyn Fn(&str) -> Option<String>,
) -> (bool, String) {
    for f in files {
        let f = clean_path(f);
        if GLOBAL_FILES.contains(&f) {
            return (true, format!("root build/toolchain config changed: {f}"));
        }
        if scoped_toolchain(f).is_some() {
            // Its users are found by scoped_toolchain_packages.
            continue;
        }
        let Some(rest) = f.strip_prefix("tools/") else {
            continue;
        };
        if is_inert_tool(f) || is_runtime_wrapper(f) || is_global_exempt_doc(f) {
            continue;
        }
        if is_graph_scoped_tool(rest) {
            // The rdeps query follows no load edge, so who a changed macro
            // reaches is not what it finds.
            if f.ends_with(".bzl") {
                return (true, format!("core toolchain directory changed: {f}"));
            }
            if matches!(path::base(f).as_str(), "BUILD" | "BUILD.bazel") {
                if let Some(why) = declares_toolchain_or_platform(f, read) {
                    return (
                        true,
                        format!("core toolchain directory changed: {f} ({why})"),
                    );
                }
            }
            continue;
        }
        return (true, format!("core toolchain directory changed: {f}"));
    }
    (false, String::new())
}

/// Calls that declare what toolchain resolution or a platform reads. Matched
/// as text, so a mention in a comment counts too: a wrong match runs more,
/// never less. `toolchain(` covers `go_toolchain(`, `rust_toolchain(`, ...
const TOOLCHAIN_OR_PLATFORM_CALLS: &[&str] = &[
    "toolchain(",
    "toolchain_type(",
    "platform(",
    "constraint_setting(",
    "constraint_value(",
];

/// Why `build` (a BUILD file) may declare a toolchain or platform, or None
/// when it does not: its content, or that of a main-repository .bzl it
/// loads (directly or through other .bzl files), has one of
/// TOOLCHAIN_OR_PLATFORM_CALLS, or one of them cannot be read. As
/// query.rs's declares_toolchain, but from `read` rather than a git tree. A
/// macro from another repository is not read.
fn declares_toolchain_or_platform(
    build: &str,
    read: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let module = crate::query::module_name(&read("MODULE.bazel").unwrap_or_default());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut todo = vec![build.to_string()];
    while let Some(p) = todo.pop() {
        if !seen.insert(p.clone()) {
            continue;
        }
        let what = if p == build {
            "it".to_string()
        } else {
            format!("{p}, which it loads,")
        };
        let Some(content) = read(&p) else {
            return Some(format!(
                "{what} could not be read, so it may declare a toolchain or platform"
            ));
        };
        if TOOLCHAIN_OR_PLATFORM_CALLS
            .iter()
            .any(|c| content.contains(c))
        {
            return Some(format!("{what} declares a toolchain or platform"));
        }
        let pkg = BTreeSet::from([package_dir(&p, read)]);
        for label in crate::query::load_labels(&content) {
            if let Some(t) = crate::query::resolve_label(&label, &p, &pkg, &module) {
                todo.push(t);
            }
        }
    }
    None
}

/// The package a file is in: the nearest directory, its own included, with
/// a BUILD or BUILD.bazel file `read` can read ("" for the root).
fn package_dir(file: &str, read: &dyn Fn(&str) -> Option<String>) -> String {
    let mut dir = path::dir(file);
    loop {
        if dir == "." || dir == "/" || dir.is_empty() {
            return String::new();
        }
        if ["BUILD", "BUILD.bazel"]
            .iter()
            .any(|b| read(&path::join(&[dir.as_str(), *b])).is_some())
        {
            return dir;
        }
        dir = path::dir(&dir);
    }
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
            "pnpm-lock.yaml" | "go.mod" | "go.sum" | "MODULE.bazel.lock"
        ) || is_pip_lock(clean)
        {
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
