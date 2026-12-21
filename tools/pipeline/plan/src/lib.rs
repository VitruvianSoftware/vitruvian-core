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

//! //tools/pipeline/plan in Rust: the presubmit planner. Given a change, it
//! decides which pipeline units CI runs, and prints the plan (JSON, the
//! GitHub matrix, targets or text) exactly as the Go planner (main.go and
//! friends, kept as :plan-go) does: same output, same messages on stderr,
//! same exit codes.

use serde::Serialize;

pub mod cli;
mod gates;
pub mod git;
pub mod query;

pub use gates::{
    check_global_impact, check_global_impact_in, check_global_impact_with,
    classify_persona_and_operation, inert_tool_paths, is_docs_only, is_pip_lock, resolve_packages,
    scoped_toolchain_dirs, scoped_toolchain_packages, GRAPH_SCOPED_TOOLS, INERT_TOOLS,
    RUNTIME_WRAPPERS,
};
pub use query::{
    build_test_rdeps_query, compute_rdeps_map, compute_unit_packages, compute_unit_reach,
    earlier_map_base, internal_query_errors, is_mac_runner, label_path, last_lines, load_rdeps_map,
    map_packages, parse_graph_edges, peek_rdeps_map_commit, reaching_query, scope_widening,
    unit_home_packages, widening_for, widening_for_go, widening_for_scoped, widening_note, GoReach,
    RdepsMap, Widening, RDEPS_MAP_SCHEMA,
};

use std::time::Instant;

/// The JSON schema version of the plan.
pub const SCHEMA_VERSION: i64 = 1;

/// Where a plan's affected tests came from.
pub const PLAN_SOURCE_MAP: &str = "rdeps-map";
pub const PLAN_SOURCE_LIVE: &str = "live-query";

macro_rules! string_enum {
    ($name:ident { $($v:ident = $s:literal),* $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($v),* }
        impl $name {
            pub fn as_str(&self) -> &'static str {
                match self { $($name::$v => $s),* }
            }
        }
        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }
    };
}

string_enum!(Persona {
    FrontendDev = "frontend-dev",
    BackendDev = "backend-dev",
    InfraEng = "infra-eng",
    PlatformAdmin = "platform-admin",
    DocsAuthor = "docs-author",
    SecurityAuditor = "security-auditor",
    FullStackDev = "fullstack-dev",
});

string_enum!(Operation {
    DocsOnly = "docs-only",
    UiFeature = "ui-feature",
    BackendApi = "backend-api",
    DatabaseMigration = "database-migration",
    InfraProvision = "infra-provision",
    DepUpdate = "dep-update",
    GlobalConfig = "global-config",
    MultiDiscipline = "multi-discipline",
});

fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// One unit of the GitHub Actions matrix.
#[derive(Clone, Debug, Default, Serialize)]
pub struct MatrixEntry {
    pub name: String,
    pub package: String,
    pub runner: String,
    pub tier: String,
    pub persona: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub test_targets: String,
    pub target_count: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub timeout_minutes: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub concurrency_group: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    pub is_required: bool,
}

/// The planner's output. Option fields are Go slices that may be nil
/// (null in JSON) rather than empty.
#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub schema_version: i64,
    pub base_rev: String,
    pub head_rev: String,
    pub duration_ms: u128,
    pub changed_files: Option<Vec<String>>,
    pub affected_packages: Option<Vec<String>>,
    pub persona: Option<Persona>,
    pub operation: Option<Operation>,
    pub is_docs_only: bool,
    pub is_global_impact: bool,
    /// "I could not work out what changed, so I am running everything", as
    /// opposed to "this change genuinely affects everything".
    pub is_degraded: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sweep_reason: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub plan_source: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub plan_source_note: String,
    pub targets: Option<Vec<String>>,
    pub target_count: usize,
    pub matrix: Vec<MatrixEntry>,
}

/// Bazel query execution, behind a trait for hermetic tests.
pub trait QueryRunner {
    /// The tests that depend on the packages, sorted.
    fn query_test_rdeps(&self, repo_root: &str, packages: &[String])
        -> Result<Vec<String>, String>;

    /// Of the `from` packages ("a/b", "" for the root), those with a target
    /// that depends on a target of the `to` packages, in the build graph of
    /// the working tree (see query::scope_widening). Err when that cannot be
    /// told, which is what a runner that cannot ask says.
    fn query_reaching(
        &self,
        _repo_root: &str,
        _from: &[String],
        _to: &[String],
    ) -> Result<Vec<String>, String> {
        Err("this query runner cannot tell".to_string())
    }
}

/// The bit of git history the earlier-map rule needs.
pub trait RevGraph {
    fn is_ancestor(&self, older: &str, newer: &str) -> bool;
    fn commits_between(&self, older: &str, newer: &str) -> Result<i64, String>;
    fn changed_files(&self, older: &str, newer: &str) -> Result<Vec<String>, String>;
}

/// A pipeline unit as the planner uses it.
#[derive(Clone, Debug)]
pub struct UnitDef {
    pub name: String,
    pub package: String,
    pub test_targets: Vec<String>,
    pub tier: String,
    pub runner: String,
    pub persona: String,
    pub concurrency_group: String,
    pub timeout_minutes: i64,
    pub depends_on: Vec<String>,
}

fn definition_of(u: unitfile::Unit) -> UnitDef {
    UnitDef {
        concurrency_group: format!("pipeline-{}", u.name),
        name: u.name,
        package: u.package,
        test_targets: u.test_targets,
        tier: u.tier,
        runner: u.runner,
        persona: u.persona,
        timeout_minutes: u.timeout_minutes,
        depends_on: u.depends_on,
    }
}

/// The units declared in one BUILD file's text.
pub fn parse_pipeline_units_from_build(content: &str, pkg: &str) -> Result<Vec<UnitDef>, String> {
    Ok(unitfile::parse(content, pkg)?
        .into_iter()
        .map(definition_of)
        .collect())
}

/// The packages a unit treats as its own: the one it is declared in, and
/// every package its test_targets name. A batched unit lists other packages'
/// tests (packages/vitruvian-sdk's mac-tools lists vitruvian-github's), and a
/// change in one of those packages must wake it just as that package's own
/// unit used to. Mac tests are tagged manual, so the live query never returns
/// them and the own-package rule is the only thing that can.
fn home_packages(u: &UnitDef) -> Vec<String> {
    unit_home_packages(&u.package, &u.test_targets)
}

/// What per-file selection reads from the dependency map.
struct PerFile<'m> {
    /// Every main-repo source file at the map's commit.
    files: std::collections::HashSet<&'m str>,
    unit_packages: &'m std::collections::BTreeMap<String, Vec<String>>,
    unit_files: &'m std::collections::BTreeMap<String, Vec<String>>,
}

impl<'m> PerFile<'m> {
    /// None when the map predates per-file selection or could not compute it.
    fn from_map(m: &'m RdepsMap) -> Option<PerFile<'m>> {
        Some(PerFile {
            files: m.files.as_ref()?.iter().map(|s| s.as_str()).collect(),
            unit_packages: m.unit_packages.as_ref()?,
            unit_files: m.unit_files.as_ref()?,
        })
    }
}

/// A change, split for per-file selection.
#[derive(Debug, Default, PartialEq)]
struct Split {
    /// Changed source files the map knows: a unit wakes for one only if its
    /// targets read it.
    files: std::collections::HashSet<String>,
    /// Package paths ("a/b", "" for the root) of everything else, which
    /// wakes a unit by package as before.
    packages: std::collections::HashSet<String>,
}

/// Splits the changed `files` into those a unit wakes for only if it reads
/// them, and the packages of the rest. A file goes per file when the map
/// knows it (`known`: it was a source file at the base), it is no BUILD or
/// .bzl file, and it resolves to exactly its own package. Everything else
/// stays per package, and so do the packages the gates added to `packages`
/// beyond the files' own (a scoped toolchain's users).
fn split_change(
    repo_root: &str,
    files: &[String],
    packages: &[String],
    known: &std::collections::HashSet<&str>,
) -> Split {
    let mut split = Split::default();
    let mut rest: Vec<String> = Vec::new();
    for f in files {
        let clean = f.strip_prefix("./").unwrap_or(f);
        let base = clean.rsplit('/').next().unwrap_or(clean);
        let build = base == "BUILD" || base == "BUILD.bazel" || base.ends_with(".bzl");
        if !build
            && known.contains(clean)
            && resolve_packages(repo_root, &[clean.to_string()]).len() == 1
        {
            split.files.insert(clean.to_string());
        } else {
            rest.push(clean.to_string());
        }
    }
    let own: std::collections::HashSet<String> =
        resolve_packages(repo_root, files).into_iter().collect();
    let mut pkgs = resolve_packages(repo_root, &rest);
    pkgs.extend(packages.iter().filter(|p| !own.contains(*p)).cloned());
    split.packages = pkgs
        .iter()
        .map(|p| {
            let c = p.strip_prefix("//").unwrap_or(p);
            c.strip_suffix(":all").unwrap_or(c).to_string()
        })
        .collect();
    split
}

fn entry(u: &UnitDef) -> MatrixEntry {
    MatrixEntry {
        name: u.name.clone(),
        package: u.package.clone(),
        runner: u.runner.clone(),
        tier: u.tier.clone(),
        persona: u.persona.clone(),
        targets: u.test_targets.clone(),
        test_targets: u.test_targets.join(" "),
        target_count: u.test_targets.len(),
        timeout_minutes: u.timeout_minutes,
        concurrency_group: u.concurrency_group.clone(),
        needs: u.depends_on.clone(),
        is_required: true,
    }
}

/// The plan engine.
pub struct Engine<'a> {
    pub repo_root: String,
    pub runner: &'a dyn QueryRunner,
    /// When set, answers the rdeps question instead of a live query. It
    /// must describe the diff base.
    pub rdeps_map: Option<RdepsMap>,
    /// The change's own files and diff base, set when the files handed to
    /// compute_plan were widened back to an older map's commit. The widening
    /// exists only so that map can answer; if it cannot and the live query
    /// runs, the live query reads the graph at HEAD and plans these instead.
    /// Without this, a queue entry tested every commit that landed since the
    /// map was built as if it were its own change (#5664's 63-minute run).
    pub own_change: Option<(Vec<String>, String)>,
}

impl<'a> Engine<'a> {
    pub fn new(repo_root: &str, runner: &'a dyn QueryRunner) -> Engine<'a> {
        Engine {
            repo_root: repo_root.to_string(),
            runner,
            rdeps_map: None,
            own_change: None,
        }
    }

    /// Every unit declared in a BUILD file under the repo root.
    pub fn discover_units(&self) -> Result<Vec<UnitDef>, String> {
        Ok(unitfile::discover(&self.repo_root)?
            .into_iter()
            .map(definition_of)
            .collect())
    }

    /// The complete change analysis.
    pub fn compute_plan(
        &self,
        files: Vec<String>,
        base_rev: &str,
        head_rev: &str,
    ) -> Result<Plan, String> {
        let start = Instant::now();
        let mut plan = Plan {
            schema_version: SCHEMA_VERSION,
            base_rev: base_rev.to_string(),
            head_rev: head_rev.to_string(),
            duration_ms: 0,
            changed_files: if files.is_empty() {
                None
            } else {
                Some(files.clone())
            },
            affected_packages: None,
            persona: None,
            operation: None,
            is_docs_only: false,
            is_global_impact: false,
            is_degraded: false,
            sweep_reason: String::new(),
            plan_source: String::new(),
            plan_source_note: String::new(),
            targets: Some(Vec::new()),
            target_count: 0,
            matrix: Vec::new(),
        };
        let done = |mut p: Plan| -> Result<Plan, String> {
            p.duration_ms = start.elapsed().as_millis();
            Ok(p)
        };

        // 1. Docs only.
        if is_docs_only(&files) {
            plan.is_docs_only = true;
            plan.persona = Some(Persona::DocsAuthor);
            plan.operation = Some(Operation::DocsOnly);
            return done(plan);
        }

        // 2. Every declared unit.
        let all_units = self
            .discover_units()
            .map_err(|e| format!("discover pipeline units: {e}"))?;

        // 3. Global impact, judged on the files that really changed. When the
        // files were widened back to an older map, the extra ones are:
        // - files that changed between the map and the base (earlier_map_base
        //   refuses the map if any of those is global);
        // - BUILD files that load a changed .bzl (widening_for refuses the
        //   map if any of those is global: its rules were rewritten);
        // - unchanged BUILD files that name a changed lockfile's hub, pulled
        //   in only so the map can name their packages' dependents (the root
        //   BUILD for pnpm, a tools/ package for Go). Nothing in those
        //   changed, so they are no root config change.
        let gated = match &self.own_change {
            Some((own_files, _)) => own_files,
            None => &files,
        };
        let (global, reason) = check_global_impact_in(&self.repo_root, gated);
        if global {
            plan.is_global_impact = true;
            plan.sweep_reason = reason;
            plan.persona = Some(Persona::PlatformAdmin);
            plan.operation = Some(Operation::GlobalConfig);
            plan.targets = Some(vec!["//...".to_string()]);
            plan.target_count = 1;
            plan.matrix = all_units.iter().map(entry).collect();
            return done(plan);
        }

        // 3b. A toolchain in a package of its own reaches the packages that
        // load its rules; when they cannot be listed, everything.
        let toolchain_users = match scoped_toolchain_packages(&self.repo_root, &files) {
            Ok(p) => p,
            Err(reason) => {
                plan.is_global_impact = true;
                plan.sweep_reason = reason;
                plan.persona = Some(Persona::PlatformAdmin);
                plan.operation = Some(Operation::GlobalConfig);
                plan.targets = Some(vec!["//...".to_string()]);
                plan.target_count = 1;
                plan.matrix = all_units.iter().map(entry).collect();
                return done(plan);
            }
        };

        // 4. Changed packages.
        let mut packages = resolve_packages(&self.repo_root, &files);
        if !toolchain_users.is_empty() {
            packages.extend(toolchain_users);
            packages.sort();
            packages.dedup();
        }
        plan.affected_packages = Some(packages.clone());
        if packages.is_empty() {
            let (p, o) = classify_persona_and_operation(&files, false, false);
            plan.persona = Some(p);
            plan.operation = Some(o);
            return done(plan);
        }

        // 5. The tests that depend on them: from the map when it covers
        // every changed package, else live.
        let mut used_map = false;
        let mut test_targets: Result<Vec<String>, String> = Ok(Vec::new());
        if let Some(m) = &self.rdeps_map {
            match m.lookup(&packages) {
                Some(t) => {
                    test_targets = Ok(t);
                    used_map = true;
                    plan.plan_source = PLAN_SOURCE_MAP.to_string();
                }
                None => {
                    if let Some((own_files, own_base)) = &self.own_change {
                        // The map cannot answer, so the widening bought
                        // nothing: plan the change's own files live.
                        let live = Engine::new(&self.repo_root, self.runner);
                        let mut p = live.compute_plan(own_files.clone(), own_base, head_rev)?;
                        let what = if p.is_degraded {
                            "the live query on this change's own files failed, so every unit runs"
                        } else {
                            "used the live query on this change's own files"
                        };
                        p.plan_source_note = format!(
                            "dependency map does not know every changed package (new package?); {what} (from {own_base}), not the commits since the map"
                        );
                        p.duration_ms = start.elapsed().as_millis();
                        return Ok(p);
                    }
                    plan.plan_source_note = "dependency map does not know every changed package (new package?); used the live query".to_string();
                }
            }
        }
        if !used_map {
            plan.plan_source = PLAN_SOURCE_LIVE.to_string();
            test_targets = self.runner.query_test_rdeps(&self.repo_root, &packages);
        }
        let test_targets = match test_targets {
            Ok(t) => t,
            Err(e) => {
                // Fail closed to a full sweep, marked degraded.
                plan.is_global_impact = true;
                plan.is_degraded = true;
                plan.sweep_reason = format!("query degraded: fallback to full sweep ({e})");
                plan.targets = Some(vec!["//...".to_string()]);
                plan.target_count = 1;
                plan.matrix = all_units.iter().map(entry).collect();
                let (p, o) = classify_persona_and_operation(&files, false, true);
                plan.persona = Some(p);
                plan.operation = Some(o);
                return done(plan);
            }
        };

        plan.target_count = test_targets.len();
        plan.targets = if test_targets.is_empty() {
            None
        } else {
            Some(test_targets.clone())
        };

        // 6. Persona and operation.
        let (p, o) = classify_persona_and_operation(&files, false, false);
        plan.persona = Some(p);
        plan.operation = Some(o);

        // 7. Match affected targets and packages to units.
        let target_set: std::collections::HashSet<&str> =
            test_targets.iter().map(|s| s.as_str()).collect();
        let pkg_prefixes: std::collections::HashSet<String> = packages
            .iter()
            .map(|p| {
                let c = p.strip_prefix("//").unwrap_or(p);
                c.strip_suffix(":all").unwrap_or(c).to_string()
            })
            .collect();
        // A macOS unit the map describes wakes only when a changed package
        // is one its own targets reach (or its own package, where it is
        // declared). The rule below goes by the unit's packages instead, and
        // is wrong for a Mac unit both ways. It wakes for any affected test
        // anywhere under them, so an Android-only change in a suite woke the
        // suite's Mac unit. And it sleeps through a package outside them
        // that the unit's targets depend on (a shared Swift package): Mac
        // tests are manual, so no affected test ever names one. Neither rule
        // contains the other; //tools/pipeline/replay counts both. Mac
        // runners are the scarcest we have (5 at a time), so they get the
        // answer the graph gives when we have it. That answer is per
        // package: a unit that uses one file of a package wakes for any
        // change in it.
        let unit_packages = if used_map {
            self.rdeps_map
                .as_ref()
                .and_then(|m| m.unit_packages.as_ref())
        } else {
            None
        };
        // Per-file selection, when the map knows every source file at the
        // base and what each unit's targets reach, by package and by file.
        // The rule above is per package: a unit that uses one file of a
        // package woke for any change in it (a catalog bump woke mac-tools,
        // which reads only catalog/src and the public key; a site publish
        // woke pulumi-stripe, which reads only the donation pages). Here a
        // changed source file the map knows wakes a unit only if its targets
        // read that file. Everything else keeps the per-package rule: BUILD
        // and .bzl files (they can change any target in the package), files
        // that are new since the base (a glob may pick them up), files no
        // target names, and the packages the gates added. The plan's targets
        // and affected_packages stay per package: build-test reads those.
        let per_file = if used_map {
            self.rdeps_map.as_ref().and_then(PerFile::from_map)
        } else {
            None
        };
        let split = per_file
            .as_ref()
            .map(|pf| split_change(&self.repo_root, &files, &packages, &pf.files));
        for u in &all_units {
            let homes = home_packages(u);
            if let (Some(pf), Some(sp)) = (&per_file, &split) {
                if let (Some(reach), Some(read)) =
                    (pf.unit_packages.get(&u.name), pf.unit_files.get(&u.name))
                {
                    let changed_home = homes.iter().any(|h| sp.packages.contains(h));
                    // A new package under one of the unit's own may hold a
                    // new test of it. Mac units never woke for that.
                    let inside = !query::is_mac_runner(&u.runner)
                        && homes.iter().any(|h| {
                            let inside = format!("{h}/");
                            sp.packages.iter().any(|p| p.starts_with(&inside))
                        });
                    if changed_home
                        || inside
                        || reach.iter().any(|p| sp.packages.contains(p))
                        || read.iter().any(|f| sp.files.contains(f))
                    {
                        plan.matrix.push(entry(u));
                    }
                    continue;
                }
                // A unit the map does not describe: the per-package rule
                // below, on every changed package.
            }
            let changed_home = homes.iter().any(|h| pkg_prefixes.contains(h));
            if let Some(reach) = unit_packages.and_then(|up| up.get(&u.name)) {
                if query::is_mac_runner(&u.runner) {
                    if changed_home || reach.iter().any(|p| pkg_prefixes.contains(p)) {
                        plan.matrix.push(entry(u));
                    }
                    continue;
                }
            }
            let mut affected = changed_home;
            if used_map {
                for h in &homes {
                    let inside = format!("{h}/");
                    if pkg_prefixes.iter().any(|p| p.starts_with(&inside)) {
                        affected = true;
                    }
                }
            }
            for tt in &u.test_targets {
                if target_set.contains(tt.as_str()) {
                    affected = true;
                    break;
                }
            }
            // A target is in one of this unit's packages when its label is
            // `//pkg:name` or `//pkg/sub:name`. A bare `//pkg` prefix would
            // also match a sibling such as `//pkg-android:name`.
            for h in &homes {
                let own = format!("//{h}:");
                let below = format!("//{h}/");
                if target_set
                    .iter()
                    .any(|at| at.starts_with(&own) || at.starts_with(&below))
                {
                    affected = true;
                }
            }
            if affected {
                plan.matrix.push(entry(u));
            }
        }
        done(plan)
    }
}

#[cfg(test)]
mod tests;
