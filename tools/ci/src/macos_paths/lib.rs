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

//! Generates and verifies the `detect-macos` path filters in `.github/workflows/ci.yaml`
//! from the Bazel dependency graph of `macos-build`'s targets, which
//! `.github/workflows/_macos-build.yaml` names.
//!
//! There are two ([`FILTERS`]): one starts the job, from every target in it,
//! and one adds Vitruvian Speaker's steps to it, from the targets of the steps
//! that run only `if: inputs.speaker`.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::process::Command;

/// The workflow whose filters are generated.
pub const DEFAULT_WORKFLOW: &str = ".github/workflows/ci.yaml";
/// The workflow with the `macos-build` job's steps, whose targets are read.
pub const DEFAULT_JOB_WORKFLOW: &str = ".github/workflows/_macos-build.yaml";

/// One generated path filter: the lines between `# BEGIN generated: <name>`
/// and `# END generated: <name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filter {
    pub name: &'static str,
    /// The job input whose steps the filter speaks for: it is built from the
    /// targets of every step with `inputs.<input>` in its `if:`. `None` is
    /// every step of the job.
    pub input: Option<&'static str>,
}

/// The filter that starts macos-build.
pub const JOB_FILTER: Filter = Filter {
    name: "macos-paths",
    input: None,
};
/// The filter that adds Vitruvian Speaker's steps to it.
pub const SPEAKER_FILTER: Filter = Filter {
    name: "macos-speaker-paths",
    input: Some("speaker"),
};
pub const FILTERS: &[Filter] = &[JOB_FILTER, SPEAKER_FILTER];

impl Filter {
    fn begin(&self) -> String {
        format!("# BEGIN generated: {}", self.name)
    }

    fn end(&self) -> String {
        format!("# END generated: {}", self.name)
    }
}

pub const FIX_COMMAND: &str =
    "bazel build //tools/ci:macos_paths && bazel-bin/tools/ci/macos_paths --write";

/// Files outside `tools/` that every macos-build run reads and no Bazel
/// dependency edge names: the Xcode pin and the action that selects it, the
/// Bazel version and configuration, the module graph, and the job itself. Not
/// ci.yaml, which only calls the job: every edit to another job there would
/// start a Mac.
pub const FIXED_ENTRIES: &[&str] = &[
    ".xcode-version",
    ".github/actions/select-xcode/**",
    ".bazelrc",
    ".bazelversion",
    "MODULE.bazel",
    "MODULE.bazel.lock",
    DEFAULT_JOB_WORKFLOW,
];

/// The `tools/` paths every macos-build run reads that `bazel query` cannot
/// see, so they cannot be derived from the targets' graph:
///
/// - `tools/bazel`: the Bazelisk wrapper that starts every `bazel` command in
///   the job (the presubmit planner calls it a runtime wrapper and relies on
///   this job to run it on macOS).
/// - `tools/{preset,java17,remote}.bazelrc`: imported by `.bazelrc`; the job
///   builds with `--config=remotecache-ci` from `tools/remote.bazelrc`.
/// - `tools/downloader.cfg`, `tools/workspace-status.sh`: named by `.bazelrc`
///   flags every build uses.
/// - `tools/toolchains/**`, `tools/platforms/**`: registered toolchains and
///   platforms. Toolchain resolution is in no dependency edge. A scoped
///   toolchain inside (Kotlin) is carved out with a `!` entry while the
///   targets do not load its rules (see `build_excludes`).
/// - `tools/crates/**`, `tools/rules_rs/**`: the `@crates` hub and the
///   `rules_rust` patches MODULE.bazel applies; the Mac targets compile Rust
///   (the publish tools, tools/desktop-package) through external repos.
/// - `tools/pnpm/**`: the pnpm workspace behind the `@npm` hub vitruvian-code's
///   Node bridge builds from.
///
/// Every other `tools/` entry in the filter comes from the graph: the
/// packages the targets depend on (`<package>/**`) and the exact BUILD and
/// .bzl files their BUILD files load. `--check` fails if any of those is not
/// covered, so a new load cannot fall outside the filter.
pub const FIXED_TOOLS_ENTRIES: &[&str] = &[
    "tools/bazel",
    "tools/preset.bazelrc",
    "tools/java17.bazelrc",
    "tools/remote.bazelrc",
    "tools/downloader.cfg",
    "tools/workspace-status.sh",
    "tools/toolchains/**",
    "tools/platforms/**",
    "tools/crates/**",
    "tools/rules_rs/**",
    "tools/pnpm/**",
];

/// A macos-build target whose own code a presubmit `pipeline_unit` already
/// builds and tests on a Mac runner whenever the planner finds it affected.
/// Its graph adds everything to the filter except its unit's home packages
/// (the unit's own package and those its test_targets name): the planner
/// starts the unit for a change there whether or not it has a dependency
/// map, and compiling the app a second time in macos-build per pull
/// request buys nothing. A package outside the homes that it depends on
/// stays (see collect_graph). macos-build still builds it on an Xcode or
/// toolchain change (FIXED_ENTRIES, FIXED_TOOLS_ENTRIES, its `tools/`
/// paths), which the planner does not map to the unit, and on every push to
/// main, which warms the remote cache the unit reads.
pub struct UnitCovered {
    /// The label as macos-build names it.
    pub target: &'static str,
    /// The `pipeline_unit` in the target's package that lists it.
    pub unit: &'static str,
}

/// Checked on every run: the unit must exist in the target's package, run
/// on a macOS runner and list the target, or the tool refuses to drop the
/// target's folders from the filter.
pub const UNIT_COVERED_TARGETS: &[UnitCovered] = &[UnitCovered {
    target: "//apps/desktop/vitruvian-atrium:VitruvianAtrium",
    unit: "vitruvian-atrium-macos",
}];

fn unit_covered(target: &str) -> Option<&'static UnitCovered> {
    UNIT_COVERED_TARGETS.iter().find(|u| u.target == target)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Print,
    Write,
    Check,
}

fn is_top_level_job_header(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("  ") else {
        return false;
    };
    if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('#') {
        return false;
    }
    let trimmed = rest.trim_end();
    trimmed.ends_with(':') && !trimmed.contains(' ')
}

fn strip_inline_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    for i in 0..bytes.len() {
        match bytes[i] {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b'#' if !in_single && !in_double && (i == 0 || bytes[i - 1].is_ascii_whitespace()) => {
                return &line[..i];
            }
            _ => {}
        }
    }
    line
}

/// The lines of the `macos-build:` job.
fn job_section(job_yaml: &str) -> Result<Vec<&str>, String> {
    let lines: Vec<&str> = job_yaml.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.trim_end() == "  macos-build:")
        .ok_or_else(|| "could not find `macos-build:` job in workflow".to_string())?;

    let mut section = Vec::new();
    for &line in &lines[start + 1..] {
        if is_top_level_job_header(line) {
            break;
        }
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') && !line.starts_with(' ') {
            break;
        }
        section.push(line);
    }
    Ok(section)
}

/// The lines of the steps in `section` whose `if:` reads `inputs.<input>`.
fn steps_reading<'a>(section: &[&'a str], input: &str) -> Vec<&'a str> {
    let reads = format!("inputs.{input}");
    let mut steps: Vec<Vec<&str>> = Vec::new();
    for &line in section {
        if line.starts_with("      - ") {
            steps.push(Vec::new());
        }
        if let Some(step) = steps.last_mut() {
            step.push(line);
        }
    }
    steps
        .into_iter()
        .filter(|step| {
            step.iter().any(|l| {
                let key = l.strip_prefix("      - ").or(l.strip_prefix("        "));
                key.and_then(|k| k.strip_prefix("if:"))
                    .is_some_and(|cond| strip_inline_comment(cond).contains(&reads))
            })
        })
        .flatten()
        .collect()
}

/// Parses Bazel targets from `bazel build`, `bazel test`, and `bazel run` lines
/// inside the `macos-build:` job, in the steps `filter` speaks for.
pub fn parse_macos_build_targets(job_yaml: &str, filter: &Filter) -> Result<Vec<String>, String> {
    let mut section = job_section(job_yaml)?;
    if let Some(input) = filter.input {
        section = steps_reading(&section, input);
    }

    let mut logical = Vec::new();
    let mut buf = String::new();
    for raw in section {
        let line = raw.trim_end_matches('\r');
        if buf.is_empty() && line.trim_start().starts_with('#') {
            continue;
        }
        if let Some(prefix) = line.trim_end().strip_suffix('\\') {
            buf.push_str(prefix);
            buf.push(' ');
            continue;
        }
        buf.push_str(line);
        logical.push(std::mem::take(&mut buf));
    }
    if !buf.is_empty() {
        logical.push(buf);
    }

    let mut targets = Vec::new();
    for line in logical {
        let code = strip_inline_comment(&line).trim();
        if code.is_empty() || code.starts_with('#') {
            continue;
        }
        let code = code.strip_prefix("- ").unwrap_or(code).trim_start();
        let code = code.strip_prefix("run:").unwrap_or(code).trim_start();
        let mut tokens = code.split_whitespace();
        let Some(cmd) = tokens.next() else {
            continue;
        };
        if cmd != "bazel" && cmd != "bazelisk" {
            continue;
        }
        let verb = tokens.find(|t| !t.starts_with('-'));
        if !matches!(verb, Some("build" | "test" | "run")) {
            continue;
        }
        for tok in tokens {
            if tok == "--" {
                break;
            }
            let clean = tok.trim_matches(|c| c == '\'' || c == '"');
            if clean.starts_with("//") && !targets.iter().any(|existing| existing == clean) {
                targets.push(clean.to_string());
            }
        }
    }

    if targets.is_empty() {
        return Err(match filter.input {
            None => "found no Bazel targets in `macos-build:` job".to_string(),
            Some(i) => format!("no `macos-build:` step with `if: inputs.{i}` runs a Bazel target"),
        });
    }
    Ok(targets)
}

fn clean_package(pkg: &str) -> Option<&str> {
    let trimmed = pkg.trim();
    if trimmed.is_empty() || trimmed.starts_with('@') {
        return None;
    }
    let clean = trimmed.strip_prefix("//").unwrap_or(trimmed);
    (!clean.is_empty()).then_some(clean)
}

fn is_tools_path(p: &str) -> bool {
    p == "tools" || p.starts_with("tools/")
}

/// Collapses a main-repo Bazel package into a `dorny/paths-filter` glob.
/// Each package maps to its own path (`<package>/**`), never to its app or
/// package root: a package's `/**` already covers its own files and its
/// non-package subdirectories, and a sibling package under the same app must
/// not start a Mac build (the Android remote is `apps/mobile/vitruvian-remote`,
/// its Mac app is `.../macmenu`). `tools/` packages are no exception: the
/// filter lists the ones the targets reach, not all of `tools/`. Returns
/// `None` for empty strings and external repo labels (`@repo//...`).
pub fn collapse_package(pkg: &str) -> Option<String> {
    clean_package(pkg).map(|clean| format!("{clean}/**"))
}

/// The workspace path of a main-repository file label
/// (`//tools/apple:defs.bzl` -> `tools/apple/defs.bzl`), or None for an
/// external one.
pub fn label_path(label: &str) -> Option<String> {
    let l = label.trim();
    let rest = l.strip_prefix("//")?;
    let (pkg, name) = rest.split_once(':')?;
    if name.is_empty() {
        return None;
    }
    Some(if pkg.is_empty() {
        name.to_string()
    } else {
        format!("{pkg}/{name}")
    })
}

/// Whether one filter entry (without its `!`) names `path`: a `<dir>/**`
/// entry everything under `<dir>/`, any other entry exactly that file. The
/// only two shapes this tool writes.
pub fn entry_matches(entry: &str, path: &str) -> bool {
    match entry.strip_suffix("/**") {
        Some(dir) => path.starts_with(&format!("{dir}/")),
        None => path == entry,
    }
}

/// Whether the filter `entries` matches `path` under `some-with-excludes`:
/// some entry names it and no `!` entry does.
pub fn filter_matches(entries: &[String], path: &str) -> bool {
    let included = entries
        .iter()
        .filter(|e| !e.starts_with('!'))
        .any(|e| entry_matches(e, path));
    let excluded = entries
        .iter()
        .filter_map(|e| e.strip_prefix('!'))
        .any(|e| entry_matches(e, path));
    included && !excluded
}

/// True when `narrow` names nothing `broad` (a `<dir>/**` glob) does not
/// already cover, and is not `broad` itself.
fn is_covered_by(narrow: &str, broad: &str) -> bool {
    if narrow == broad || !broad.ends_with("/**") {
        return false;
    }
    let probe = narrow.strip_suffix("/**").unwrap_or(narrow);
    entry_matches(broad, probe)
}

/// What the Bazel queries found for the macos-build targets.
#[derive(Debug, Clone, Default)]
pub struct Graph {
    /// Packages the targets that are not unit-covered reach: their
    /// dependencies and the packages of the files their BUILD files load.
    pub packages: Vec<String>,
    /// Packages every macos-build target depends on, unit-covered ones
    /// included.
    pub all_dep_packages: Vec<String>,
    /// Labels of the BUILD and .bzl files every macos-build target's graph
    /// loads (`buildfiles(deps(...))`).
    pub build_files: Vec<String>,
}

impl Graph {
    fn main_repo_packages(&self) -> impl Iterator<Item = &str> {
        self.packages
            .iter()
            .chain(&self.all_dep_packages)
            .filter_map(|p| clean_package(p))
    }

    /// The main-repository `tools/` files the targets' BUILD files load.
    fn tools_build_files(&self) -> Vec<String> {
        self.build_files
            .iter()
            .filter_map(|l| label_path(l))
            .filter(|p| is_tools_path(p))
            .collect()
    }

    /// The `tools/` packages any macos-build target depends on.
    fn tools_dep_packages(&self) -> Vec<String> {
        self.all_dep_packages
            .iter()
            .filter_map(|p| clean_package(p))
            .filter(|p| is_tools_path(p))
            .map(str::to_string)
            .collect()
    }

    /// Every `tools/` path the macos-build targets read that the filter
    /// must match: each loaded BUILD/.bzl file, and the BUILD file of each
    /// package they depend on (standing for the package).
    pub fn required_tools_paths(&self) -> Vec<String> {
        let mut out: BTreeSet<String> = self.tools_build_files().into_iter().collect();
        for p in self.tools_dep_packages() {
            out.insert(format!("{p}/BUILD"));
        }
        out.into_iter().collect()
    }
}

/// Builds the sorted, deduplicated include globs: FIXED_ENTRIES,
/// FIXED_TOOLS_ENTRIES, the packages of the targets that are not
/// unit-covered (`<package>/**`, `tools/` ones excepted), the `tools/`
/// packages any target depends on (`<package>/**`), and the exact `tools/`
/// BUILD and .bzl files any target's graph loads.
pub fn build_globs(graph: &Graph) -> Vec<String> {
    let mut set = BTreeSet::new();
    for entry in FIXED_ENTRIES.iter().chain(FIXED_TOOLS_ENTRIES) {
        set.insert((*entry).to_string());
    }
    for pkg in &graph.packages {
        if let Some(clean) = clean_package(pkg) {
            if !is_tools_path(clean) {
                set.insert(format!("{clean}/**"));
            }
        }
    }
    for pkg in graph.tools_dep_packages() {
        set.insert(format!("{pkg}/**"));
    }
    for file in graph.tools_build_files() {
        set.insert(file);
    }
    // Drop any entry a broader glob in the list already covers.
    let all: Vec<String> = set.iter().cloned().collect();
    set.into_iter()
        .filter(|g| !all.iter().any(|other| is_covered_by(g, other)))
        .collect()
}

/// The quantifier the detect-macos step must use for `!` entries to work: a
/// file matches when some entry matches it and no `!` entry does. Under the
/// default (`some`) a `!` entry matches every file it does not name.
pub const EXCLUDE_QUANTIFIER: &str = "predicate-quantifier: 'some-with-excludes'";

/// The tools/ paths that may be carved out of an included glob: each of the
/// presubmit planner's inert tools, and each scoped toolchain with the
/// repository its rules load from. Paths have no trailing slash; `is_dir`
/// tells `tools/agent-app` (a folder) from `tools/repin` (a file).
struct Candidate {
    path: String,
    is_dir: bool,
    repo: Option<&'static str>,
}

fn exclude_candidates() -> Vec<Candidate> {
    let mut out: Vec<Candidate> = plan::inert_tool_paths()
        .into_iter()
        .map(|p| match p.strip_suffix('/') {
            Some(dir) => Candidate {
                path: dir.to_string(),
                is_dir: true,
                repo: None,
            },
            None => Candidate {
                path: p,
                is_dir: false,
                repo: None,
            },
        })
        .collect();
    for (dir, repo) in plan::scoped_toolchain_dirs() {
        out.push(Candidate {
            path: dir.trim_end_matches('/').to_string(),
            is_dir: true,
            repo: Some(repo),
        });
    }
    out
}

/// The `!` entries that carve paths out of an included glob: each candidate
/// (an inert tool, or a scoped toolchain such as Kotlin inside
/// `tools/toolchains/**`) that some include covers and the macos-build
/// targets do not reach. A candidate no include covers needs no `!` entry.
///
/// A candidate is reached when a queried package (a target's dependency, or
/// the package of a .bzl file one loads) sits in it; a scoped toolchain also
/// when a package of its rules' repository (`@rules_kotlin//...`) is in the
/// graph. A path the Mac build reads at run time with no Bazel edge must be
/// declared as `data` on the target that reads it (tools/desktop-package
/// declares tools/sync-downloads' sources that way), or this cannot see it.
/// Sorted.
pub fn build_excludes(graph: &Graph, includes: &[String]) -> Vec<String> {
    unreached_candidates(graph)
        .into_iter()
        .filter(|(_, probe)| includes.iter().any(|g| entry_matches(g, probe)))
        .map(|(entry, _)| entry)
        .collect()
}

/// Each candidate the macos-build targets do not reach, as its `!` entry
/// and a path inside it to test coverage with. Sorted by entry.
fn unreached_candidates(graph: &Graph) -> Vec<(String, String)> {
    let pkgs: Vec<String> = graph
        .main_repo_packages()
        .map(str::to_string)
        .chain(graph.tools_build_files().iter().map(|f| {
            f.rsplit_once('/')
                .map_or(String::new(), |(d, _)| d.to_string())
        }))
        .collect();
    let externals: Vec<&String> = graph
        .packages
        .iter()
        .chain(&graph.all_dep_packages)
        .filter(|p| p.trim().starts_with('@'))
        .collect();
    let mut out = std::collections::BTreeMap::new();
    for c in exclude_candidates() {
        let in_graph = pkgs
            .iter()
            .any(|p| p == &c.path || p.starts_with(&format!("{}/", c.path)));
        let repo_in_graph = c
            .repo
            .is_some_and(|r| externals.iter().any(|p| p.contains(r)));
        if in_graph || repo_in_graph {
            continue;
        }
        let (entry, probe) = if c.is_dir {
            (format!("!{}/**", c.path), format!("{}/BUILD", c.path))
        } else {
            (format!("!{}", c.path), c.path.clone())
        };
        out.insert(entry, probe);
    }
    out.into_iter().collect()
}

/// The query whose packages the filter is built from: the targets'
/// dependencies, and the files those packages' BUILD files load (.bzl
/// macros), which `deps()` does not list.
pub fn query_expression(targets: &[String]) -> String {
    let set = format!("set({})", targets.join(" "));
    format!("deps({set}) + buildfiles(deps({set}))")
}

/// The query that finds `unit`'s metadata target in `package`.
pub fn unit_meta_query(package: &str, unit: &str) -> String {
    format!(
        "attr(name, \"^{}\\.pipeline_meta$\", //{package}:*)",
        unit.replace('.', "\\.")
    )
}

/// Runs `bazel query --noshow_progress <args>` and returns its stdout lines.
pub fn bazel_query(bazel: &str, args: &[String]) -> Result<Vec<String>, String> {
    let output = Command::new(bazel)
        .args(["query", "--noshow_progress"])
        .args(args)
        .output()
        .map_err(|e| format!("failed to run `{bazel} query`: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "`{bazel} query` exited with {}: {}",
            output
                .status
                .code()
                .map_or_else(|| "signal".to_string(), |c| c.to_string()),
            stderr.trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.lines().map(|l| l.trim().to_string()).collect())
}

/// Splits macos-build's targets into the ones built from the graph and the
/// unit-covered ones, and runs the queries the filter is built from.
/// `query` runs `bazel query` with the given arguments.
///
/// A unit-covered target drops from the filter only the packages its unit
/// treats as its own (the planner's home_packages: the unit's package and
/// the packages its test_targets name). The planner wakes the unit for a
/// change there on every path. A package outside them that the target
/// depends on (packages/peripherals for Atrium) wakes the unit only when
/// the planner has a current rdeps map; when it plans live, no affected
/// test names it (Mac tests are manual). So such a package stays in this
/// filter, as do the target's tools/ paths.
pub fn collect_graph(
    targets: &[String],
    query: &mut dyn FnMut(&[String]) -> Result<Vec<String>, String>,
) -> Result<Graph, String> {
    if targets.is_empty() {
        return Err("cannot query an empty target list".to_string());
    }
    let graph_targets: Vec<String> = targets
        .iter()
        .filter(|t| unit_covered(t).is_none())
        .cloned()
        .collect();
    let covered_targets: Vec<String> = targets
        .iter()
        .filter(|t| unit_covered(t).is_some())
        .cloned()
        .collect();
    let mut homes: BTreeSet<String> = BTreeSet::new();
    for t in &covered_targets {
        if let Some(u) = unit_covered(t) {
            homes.extend(verify_unit_covers(u, query)?);
        }
    }
    let all = format!("set({})", targets.join(" "));
    let mut packages = if graph_targets.is_empty() {
        Vec::new()
    } else {
        query(&[
            "--output=package".to_string(),
            query_expression(&graph_targets),
        ])?
    };
    if !covered_targets.is_empty() {
        let covered = query(&[
            "--output=package".to_string(),
            query_expression(&covered_targets),
        ])?;
        packages.extend(covered.into_iter().filter(|p| {
            let clean = p.trim();
            let clean = clean.strip_prefix("//").unwrap_or(clean);
            !homes.contains(clean)
        }));
    }
    let all_dep_packages = query(&["--output=package".to_string(), format!("deps({all})")])?;
    let build_files = query(&[
        "--output=label".to_string(),
        format!("buildfiles(deps({all}))"),
    ])?;
    Ok(Graph {
        packages,
        all_dep_packages,
        build_files,
    })
}

/// The first `"key": "value"` string in a unit's metadata (backslashes
/// already removed).
fn meta_string(meta: &str, key: &str) -> Option<String> {
    let start = meta.find(&format!("\"{key}\": \""))? + key.len() + 5;
    let rest = &meta[start..];
    Some(rest[..rest.find('"')?].to_string())
}

/// The strings in a unit's metadata list `key`.
fn meta_list(meta: &str, key: &str) -> Vec<String> {
    let Some(i) = meta.find(&format!("\"{key}\": [")) else {
        return Vec::new();
    };
    let rest = &meta[i + key.len() + 5..];
    let body = &rest[..rest.find(']').unwrap_or(rest.len())];
    body.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// Fails unless `u.unit` is a pipeline_unit in the target's package that
/// runs on a macOS runner and lists the target. Returns the unit's home
/// packages, as the planner's home_packages computes them: its own package
/// and the package of each `//` label in its test_targets.
fn verify_unit_covers(
    u: &UnitCovered,
    query: &mut dyn FnMut(&[String]) -> Result<Vec<String>, String>,
) -> Result<Vec<String>, String> {
    let (pkg, name) = u
        .target
        .strip_prefix("//")
        .and_then(|r| r.split_once(':'))
        .ok_or_else(|| {
            format!(
                "unit-covered target `{}` is not a //pkg:name label",
                u.target
            )
        })?;
    let out = query(&["--output=build".to_string(), unit_meta_query(pkg, u.unit)])?
        .join("\n")
        .replace('\\', "");
    let mac_runner = out.contains("\"runner\": \"xcode-") || out.contains("\"runner\": \"macos");
    let targets = meta_list(&out, "test_targets");
    let lists = targets
        .iter()
        .any(|t| t == &format!(":{name}") || t == u.target);
    let home = meta_string(&out, "package");
    if meta_string(&out, "name").as_deref() == Some(u.unit)
        && mac_runner
        && lists
        && home.as_deref() == Some(pkg)
    {
        let mut homes = vec![pkg.to_string()];
        for t in &targets {
            let Some(rest) = t.strip_prefix("//") else {
                continue;
            };
            let p = rest.split(':').next().unwrap_or("");
            let p = p.strip_suffix("/...").unwrap_or(p);
            if !p.is_empty() && p != "..." && !homes.iter().any(|h| h == p) {
                homes.push(p.to_string());
            }
        }
        return Ok(homes);
    }
    Err(format!(
        "`{}` is in UNIT_COVERED_TARGETS, but no pipeline_unit `{}` in //{pkg} runs on a macOS runner and lists it. \
         Without that unit its folders must stay in the filter: fix the unit or remove the entry.",
        u.target, u.unit
    ))
}

fn find_marker_bounds(lines: &[&str], filter: &Filter) -> Result<(usize, usize), String> {
    let (begin_marker, end_marker) = (filter.begin(), filter.end());
    let begins: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim() == begin_marker)
        .map(|(i, _)| i)
        .collect();
    let ends: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim() == end_marker)
        .map(|(i, _)| i)
        .collect();

    if begins.len() != 1 || ends.len() != 1 {
        return Err(format!(
            "expected exactly one `{begin_marker}` and one `{end_marker}` (found {} begin, {} end)",
            begins.len(),
            ends.len()
        ));
    }
    let begin = begins[0];
    let end = ends[0];
    if begin >= end {
        return Err(format!(
            "`{begin_marker}` (line {}) must appear before `{end_marker}` (line {})",
            begin + 1,
            end + 1
        ));
    }
    Ok((begin, end))
}

/// Extracts the YAML list entries between `filter`'s markers.
pub fn extract_marker_entries(content: &str, filter: &Filter) -> Result<Vec<String>, String> {
    let lines: Vec<&str> = content.lines().collect();
    let (begin, end) = find_marker_bounds(&lines, filter)?;
    let mut entries = Vec::new();
    for &line in &lines[begin + 1..end] {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let item = t.strip_prefix("- ").unwrap_or(t).trim();
        let clean = item.trim_matches(|c| c == '\'' || c == '"');
        if !clean.is_empty() {
            entries.push(clean.to_string());
        }
    }
    Ok(entries)
}

/// Rewrites only the lines between `filter`'s markers, preserving indentation.
pub fn rewrite_marker_block(
    content: &str,
    filter: &Filter,
    globs: &[String],
) -> Result<String, String> {
    let lines: Vec<&str> = content.lines().collect();
    let (begin, end) = find_marker_bounds(&lines, filter)?;
    let begin_line = lines[begin];
    let indent_len = begin_line.len() - begin_line.trim_start().len();
    let indent = &begin_line[..indent_len];

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + globs.len());
    for &l in &lines[..=begin] {
        out.push(l.to_string());
    }
    for g in globs {
        out.push(format!("{indent}- '{g}'"));
    }
    for &l in &lines[end..] {
        out.push(l.to_string());
    }
    let mut joined = out.join("\n");
    if content.ends_with('\n') {
        joined.push('\n');
    }
    Ok(joined)
}

fn usage() -> &'static str {
    "Usage: macos_paths [--write | --check] [--workflow <path>] [--job-workflow <path>] [--bazel <bin>]\n"
}

/// `query` runs `bazel query` with `bazel` as the binary and the given
/// arguments, returning stdout lines.
pub fn run_with_query<F>(
    args: &[String],
    out: &mut dyn Write,
    err: &mut dyn Write,
    mut query: F,
) -> i32
where
    F: FnMut(&str, &[String]) -> Result<Vec<String>, String>,
{
    let mut mode = Mode::Print;
    let mut workflow = DEFAULT_WORKFLOW.to_string();
    let mut job_workflow = DEFAULT_JOB_WORKFLOW.to_string();
    let mut bazel = "bazel".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--write" => {
                if mode == Mode::Check {
                    let _ = writeln!(err, "macos_paths: cannot pass both --write and --check");
                    return 2;
                }
                mode = Mode::Write;
            }
            "--check" => {
                if mode == Mode::Write {
                    let _ = writeln!(err, "macos_paths: cannot pass both --write and --check");
                    return 2;
                }
                mode = Mode::Check;
            }
            "--workflow" => {
                i += 1;
                if i >= args.len() {
                    let _ = writeln!(err, "macos_paths: --workflow requires a path");
                    return 2;
                }
                workflow = args[i].clone();
            }
            "--job-workflow" => {
                i += 1;
                if i >= args.len() {
                    let _ = writeln!(err, "macos_paths: --job-workflow requires a path");
                    return 2;
                }
                job_workflow = args[i].clone();
            }
            "--bazel" => {
                i += 1;
                if i >= args.len() {
                    let _ = writeln!(err, "macos_paths: --bazel requires a binary");
                    return 2;
                }
                bazel = args[i].clone();
            }
            "-h" | "--help" => {
                let _ = write!(out, "{}", usage());
                return 0;
            }
            other => {
                let _ = writeln!(err, "macos_paths: unknown argument `{other}`");
                let _ = write!(err, "{}", usage());
                return 2;
            }
        }
        i += 1;
    }

    let read =
        |path: &str| fs::read_to_string(path).map_err(|e| format!("failed to read `{path}`: {e}"));
    let (mut content, job) = match read(&workflow).and_then(|c| Ok((c, read(&job_workflow)?))) {
        Ok(both) => both,
        Err(e) => {
            let _ = writeln!(err, "macos_paths: {e}");
            return 1;
        }
    };

    let mut plans = Vec::new();
    for filter in FILTERS {
        match plan(&job, filter, &mut |a: &[String]| query(&bazel, a)) {
            Ok(p) => plans.push(p),
            Err(e) => {
                let _ = writeln!(err, "macos_paths: {}: {e}", filter.name);
                return 1;
            }
        }
    }

    match mode {
        Mode::Print => {
            for p in &plans {
                let _ = writeln!(out, "# {}", p.filter.name);
                for g in p.entries() {
                    let _ = writeln!(out, "- '{g}'");
                }
            }
            0
        }
        Mode::Write => {
            for p in &plans {
                content = match rewrite_marker_block(&content, &p.filter, &p.entries()) {
                    Ok(u) => u,
                    Err(e) => {
                        let _ = writeln!(err, "macos_paths: {e}");
                        return 1;
                    }
                };
            }
            if let Err(e) = fs::write(&workflow, content) {
                let _ = writeln!(err, "macos_paths: failed to write `{workflow}`: {e}");
                return 1;
            }
            for p in &plans {
                let _ = writeln!(
                    out,
                    "macos_paths: updated {} in `{workflow}` ({} entries)",
                    p.filter.name,
                    p.entries().len()
                );
            }
            0
        }
        // Every filter is checked, so one run names all the drift.
        Mode::Check => plans
            .iter()
            .map(|p| check_filter(p, &workflow, &content, out, err))
            .max()
            .unwrap_or(1),
    }
}

/// What one filter should hold, and the graph it came from.
struct Plan {
    filter: Filter,
    graph: Graph,
    globs: Vec<String>,
    excludes: Vec<String>,
}

impl Plan {
    fn entries(&self) -> Vec<String> {
        [self.globs.clone(), self.excludes.clone()].concat()
    }
}

fn plan(
    job: &str,
    filter: &Filter,
    query: &mut dyn FnMut(&[String]) -> Result<Vec<String>, String>,
) -> Result<Plan, String> {
    let targets = parse_macos_build_targets(job, filter)?;
    let graph = collect_graph(&targets, query)?;
    let globs = build_globs(&graph);
    let excludes = build_excludes(&graph, &globs);
    let plan = Plan {
        filter: *filter,
        graph,
        globs,
        excludes,
    };

    // The generator's own guarantee, checked rather than assumed: every
    // tools/ path the targets read is matched by what it writes.
    let entries = plan.entries();
    let uncovered: Vec<String> = plan
        .graph
        .required_tools_paths()
        .into_iter()
        .filter(|p| !filter_matches(&entries, p))
        .collect();
    if !uncovered.is_empty() {
        return Err(format!(
            "generated filter does not cover {}",
            uncovered.join(", ")
        ));
    }
    Ok(plan)
}

/// 0 when the committed filter is what `plan` asks for; otherwise 1, with
/// every difference written to `err`.
fn check_filter(
    plan: &Plan,
    workflow: &str,
    content: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Plan {
        filter,
        graph,
        globs,
        excludes,
    } = plan;
    // The included paths must be exactly the generated ones. The `!`
    // entries may be fewer than generated (that only skips less, so a
    // planner change that marks a new tool inert does not force a
    // workflow edit), but never one the planner calls global.
    let actual = match extract_marker_entries(content, filter) {
        Ok(a) => a,
        Err(e) => {
            let _ = writeln!(err, "macos_paths: {e}");
            return 1;
        }
    };
    let allowed: BTreeSet<&str> = excludes.iter().map(String::as_str).collect();
    let kept: Vec<String> = actual
        .iter()
        .filter(|e| e.starts_with('!'))
        .filter(|e| allowed.contains(e.as_str()))
        .cloned()
        .collect();
    let unsafe_excludes: Vec<&String> = actual
        .iter()
        .filter(|e| e.starts_with('!') && !allowed.contains(e.as_str()))
        .collect();
    // Every tools/ file the targets' BUILD files load, and every tools/
    // package they depend on, must be matched.
    let uncovered: Vec<String> = graph
        .required_tools_paths()
        .into_iter()
        .filter(|p| !filter_matches(&actual, p))
        .collect();
    let mut want = globs.clone();
    want.extend(excludes.iter().filter(|e| kept.contains(e)).cloned());
    let expected = match rewrite_marker_block(content, filter, &want) {
        Ok(u) => u,
        Err(e) => {
            let _ = writeln!(err, "macos_paths: {e}");
            return 1;
        }
    };
    let quantifier_missing = !kept.is_empty() && !content.contains(EXCLUDE_QUANTIFIER);
    if content == expected
        && unsafe_excludes.is_empty()
        && uncovered.is_empty()
        && !quantifier_missing
    {
        let skipped = excludes.len() - kept.len();
        let _ = writeln!(
            out,
            "macos_paths: {} in `{workflow}` is up to date ({} entries{})",
            filter.name,
            actual.len(),
            if skipped > 0 {
                format!("; {skipped} more tools/ path(s) could be excluded with --write")
            } else {
                String::new()
            }
        );
        return 0;
    }

    let _ = writeln!(
        err,
        "macos_paths: {} in `{workflow}` drifted from the Bazel graph.",
        filter.name
    );
    let unreached: BTreeSet<String> = unreached_candidates(graph)
        .into_iter()
        .map(|(e, _)| e)
        .collect();
    for e in &unsafe_excludes {
        if unreached.contains(e.as_str()) {
            let _ = writeln!(
                err,
                "  unneeded exclude: {e} (no included path covers it; drop it)"
            );
        } else {
            let _ = writeln!(
                err,
                "  unsafe exclude: {e} (not an inert tool or an unused scoped toolchain)"
            );
        }
    }
    for p in &uncovered {
        let _ = writeln!(
            err,
            "  uncovered tools/ path: {p} (the macos-build targets load or depend on it)"
        );
    }
    if quantifier_missing {
        let _ = writeln!(
            err,
            "  the detect-macos step needs `{EXCLUDE_QUANTIFIER}` for its `!` entries to work"
        );
    }
    let actual_set: BTreeSet<&str> = actual
        .iter()
        .filter(|e| !e.starts_with('!'))
        .map(String::as_str)
        .collect();
    let expected_set: BTreeSet<&str> = globs.iter().map(String::as_str).collect();
    for missing in expected_set.difference(&actual_set) {
        let _ = writeln!(err, "  missing: {missing}");
    }
    for extra in actual_set.difference(&expected_set) {
        let _ = writeln!(err, "  extra:   {extra}");
    }
    let _ = writeln!(err, "Fix by running:\n  {FIX_COMMAND}");
    1
}

pub fn run(args: &[String]) -> i32 {
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    if std::env::var_os("BUILD_WORKSPACE_DIRECTORY").is_some() {
        let _ = writeln!(
            stderr,
            "macos_paths: do not invoke via `bazel run` because it runs `bazel query` itself. Run:\n  {FIX_COMMAND}"
        );
        return 2;
    }
    run_with_query(args, &mut stdout, &mut stderr, bazel_query)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempFile {
        dir: PathBuf,
        path: PathBuf,
    }

    impl TempFile {
        fn new(name: &str, contents: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let base = std::env::var_os("TEST_TMPDIR")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            let dir = base.join(format!(
                "macos-paths-test-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join(name);
            fs::write(&path, contents).unwrap();
            // The job's own workflow, beside the one with the filters.
            fs::write(dir.join("_macos-build.yaml"), SAMPLE_JOB).unwrap();
            Self { dir, path }
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    const SAMPLE_CI: &str = "\
name: CI
jobs:
  detect-macos:
    steps:
      - uses: dorny/paths-filter@abc
        with:
          predicate-quantifier: 'some-with-excludes'
          filters: |
            macos:
              # Explanatory comment kept outside markers.
              # BEGIN generated: macos-paths
              - 'stale/entry/**'
              # END generated: macos-paths
            speaker:
              # BEGIN generated: macos-speaker-paths
              # END generated: macos-speaker-paths

  macos-build:
    needs: [queued, detect-macos]
    uses: ./.github/workflows/_macos-build.yaml
";

    const SAMPLE_JOB: &str = "\
name: macOS build
jobs:
  macos-build:
    runs-on: xcode-27
    steps:
      - name: Restore a cache
        if: inputs.speaker && github.ref != 'refs/heads/main'
        uses: actions/cache/restore@abc
      - name: Build macOS apps
        run: |
          cache=()
          bazel build \"${cache[@]}\" --config=macos-app //apps/desktop/vitruvian-code/... //apps/desktop/vitruvian-code/macos:VitruvianCode
          bazel test \"${cache[@]}\" --config=macos-app //apps/desktop/vitruvian-code/macos:VitruvianCodeTests
          bazel build \"${cache[@]}\" --config=macos-app \\
            //apps/mobile/vitruvian-remote/macmenu:VitruvianRemote \\
            //apps/desktop/vitruvian-atrium:VitruvianAtrium # trailing comment
      # A comment on inputs.speaker belongs to no step's condition.
      - name: Check Speaker
        if: inputs.speaker # not on every change
        run: |
          bazel test \"${cache[@]}\" --config=macos-app --test_env=REQUIRE_BASH32=1 //tools/desktop-package:package-desktop_test
          bazel run \"${cache[@]}\" --config=macos-app //apps/desktop/vitruvian-speaker:publish -- --dry-run
      - if: github.event_name == 'push' # inputs.speaker is not read here
        run: bazel build //apps/desktop/vitruvian-code/macos:VitruvianCode

  other:
    steps:
      - run: bazel build //should/not/be/parsed:target
";

    /// The metadata `bazel query --output=build` prints for Atrium's unit.
    const ATRIUM_UNIT_META: &str = r#"_write_file(
  name = "vitruvian-atrium-macos.pipeline_meta",
  content = ["{\n  \"name\": \"vitruvian-atrium-macos\",\n  \"package\": \"apps/desktop/vitruvian-atrium\",\n  \"runner\": \"xcode-27\",\n  \"test_targets\": [\n    \":VitruvianAtrium\",\n    \":unit_tests\"\n  ]\n}", ""],
)"#;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// A fake `bazel query`: `packages` answers the graph targets' package
    /// query, `deps` the all-target deps query, `files` the buildfiles
    /// label query, `meta` the unit metadata query. Records every call.
    struct Fake {
        packages: Vec<String>,
        covered: Vec<String>,
        deps: Vec<String>,
        files: Vec<String>,
        meta: String,
        /// The same answers for the Speaker steps' targets.
        speaker_packages: Vec<String>,
        speaker_files: Vec<String>,
        calls: Vec<Vec<String>>,
    }

    impl Fake {
        fn new(packages: &[&str], deps: &[&str], files: &[&str]) -> Self {
            Self {
                packages: lines(packages),
                covered: Vec::new(),
                deps: lines(deps),
                files: lines(files),
                meta: ATRIUM_UNIT_META.to_string(),
                speaker_packages: lines(&[
                    "apps/desktop/vitruvian-speaker",
                    "packages/colab-gpu",
                    "tools/desktop-package",
                ]),
                speaker_files: lines(&["//tools/desktop-package:BUILD", "//tools/apple:defs.bzl"]),
                calls: Vec::new(),
            }
        }

        fn answer(&mut self, args: &[String]) -> Result<Vec<String>, String> {
            self.calls.push(args.to_vec());
            // The Speaker steps' queries name no other app.
            if args
                .last()
                .is_some_and(|q| q.contains("vitruvian-speaker:") && !q.contains("vitruvian-code/"))
            {
                return Ok(if args[0] == "--output=label" {
                    self.speaker_files.clone()
                } else {
                    self.speaker_packages.clone()
                });
            }
            match args[0].as_str() {
                "--output=build" => Ok(self.meta.lines().map(str::to_string).collect()),
                "--output=label" => Ok(self.files.clone()),
                "--output=package"
                    if args[1].contains("buildfiles") && args[1].contains("vitruvian-atrium:") =>
                {
                    Ok(self.covered.clone())
                }
                "--output=package" if args[1].contains("buildfiles") => Ok(self.packages.clone()),
                "--output=package" => Ok(self.deps.clone()),
                other => Err(format!("unexpected query {other}")),
            }
        }
    }

    fn graph(packages: &[&str], deps: &[&str], files: &[&str]) -> Graph {
        Graph {
            packages: lines(packages),
            all_dep_packages: lines(deps),
            build_files: lines(files),
        }
    }

    /// A Mac graph shaped like the real one: the graph targets reach
    /// vitruvian-code, a shared package and tools/apple; Atrium alone
    /// reaches its own folder, a package only it uses, and loads
    /// tools/delivery:defs.bzl.
    fn sample_fake() -> Fake {
        let mut f = Fake::new(
            &[
                "@platforms//os",
                "apps/desktop/vitruvian-code/macos",
                "packages/sentry-lite",
                "tools/apple",
                "tools/pipeline",
            ],
            &[
                "@platforms//os",
                "apps/desktop/vitruvian-atrium",
                "apps/desktop/vitruvian-code/macos",
                "packages/atrium-only",
                "packages/sentry-lite",
                "tools/apple",
                "tools/desktop-package",
            ],
            &[
                "@bazel_skylib//lib:paths.bzl",
                "//apps/desktop/vitruvian-atrium:BUILD",
                "//apps/desktop/vitruvian-atrium:bazel/sources.bzl",
                "//packages/atrium-only:BUILD",
                "//tools/apple:BUILD",
                "//tools/apple:defs.bzl",
                "//tools/delivery:BUILD",
                "//tools/delivery:defs.bzl",
                "//tools/desktop-package:BUILD",
                "//tools/pipeline:BUILD",
                "//tools/pipeline:defs.bzl",
            ],
        );
        f.covered = lines(&[
            "@platforms//os",
            "apps/desktop/vitruvian-atrium",
            "packages/atrium-only",
            "packages/sentry-lite",
            "tools/apple",
            "tools/delivery",
        ]);
        f
    }

    fn run_mode(wf: &str, mode: &str, fake: &mut Fake) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run_with_query(
            &[
                mode.into(),
                "--workflow".into(),
                wf.to_string(),
                "--job-workflow".into(),
                format!("{}/_macos-build.yaml", wf.rsplit_once('/').unwrap().0),
            ],
            &mut out,
            &mut err,
            |_, a| fake.answer(a),
        );
        (
            code,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
        )
    }

    #[test]
    fn collapses_packages_and_drops_external_repos() {
        assert_eq!(
            collapse_package("apps/desktop/vitruvian-code/macos").as_deref(),
            Some("apps/desktop/vitruvian-code/macos/**")
        );
        assert_eq!(
            collapse_package("apps/mobile/vitruvian-remote/macmenu").as_deref(),
            Some("apps/mobile/vitruvian-remote/macmenu/**")
        );
        assert_eq!(
            collapse_package("packages/vitruvian-sdk/consumers").as_deref(),
            Some("packages/vitruvian-sdk/consumers/**")
        );
        // A tools/ package is its own folder, never all of tools/.
        assert_eq!(
            collapse_package("tools/apple").as_deref(),
            Some("tools/apple/**")
        );
        assert_eq!(collapse_package("@rules_swift//swift"), None);
        assert_eq!(collapse_package("@@apple_support+//xcode"), None);
        assert_eq!(collapse_package(""), None);
    }

    #[test]
    fn label_paths_and_entry_matching() {
        assert_eq!(
            label_path("//tools/apple:defs.bzl").as_deref(),
            Some("tools/apple/defs.bzl")
        );
        assert_eq!(
            label_path("//apps/x:bazel/sources.bzl").as_deref(),
            Some("apps/x/bazel/sources.bzl")
        );
        assert_eq!(label_path("//:BUILD").as_deref(), Some("BUILD"));
        assert_eq!(label_path("@bazel_skylib//lib:paths.bzl"), None);

        assert!(entry_matches("tools/apple/**", "tools/apple/defs.bzl"));
        assert!(!entry_matches(
            "tools/apple/**",
            "tools/apple-signing/BUILD"
        ));
        assert!(entry_matches("tools/bazel", "tools/bazel"));
        assert!(!entry_matches("tools/bazel", "tools/bazel-cache/BUILD"));

        let entries = lines(&["tools/toolchains/**", "!tools/toolchains/kotlin/**"]);
        assert!(filter_matches(&entries, "tools/toolchains/BUILD"));
        assert!(!filter_matches(&entries, "tools/toolchains/kotlin/BUILD"));
        assert!(!filter_matches(&entries, "tools/ci/BUILD"));
    }

    #[test]
    fn package_under_an_app_never_widens_to_the_app_root() {
        // The Android remote shares an app root with its Mac app. A change to
        // the Android-only side must not match the Mac filter.
        let globs = build_globs(&graph(&["apps/mobile/vitruvian-remote/macmenu"], &[], &[]));
        assert!(globs.contains(&"apps/mobile/vitruvian-remote/macmenu/**".to_string()));
        assert!(
            !globs.contains(&"apps/mobile/vitruvian-remote/**".to_string()),
            "app root must not appear: {globs:?}"
        );
        assert!(!filter_matches(
            &globs,
            "apps/mobile/vitruvian-remote/android/app/build.gradle"
        ));
    }

    #[test]
    fn build_globs_drops_entries_covered_by_a_broader_glob() {
        let globs = build_globs(&graph(
            &["packages/swift", "packages/swift/SentryLite"],
            &[],
            &[],
        ));
        assert!(globs.contains(&"packages/swift/**".to_string()));
        assert!(!globs.contains(&"packages/swift/SentryLite/**".to_string()));

        let narrow = build_globs(&graph(&["packages/swift/SentryLite"], &[], &[]));
        assert!(narrow.contains(&"packages/swift/SentryLite/**".to_string()));
        assert!(!narrow.contains(&"packages/swift/**".to_string()));

        // A loaded file inside a package the targets depend on is not listed
        // on its own.
        let g = build_globs(&graph(
            &[],
            &["tools/apple"],
            &["//tools/apple:defs.bzl", "//tools/pipeline:defs.bzl"],
        ));
        assert!(g.contains(&"tools/apple/**".to_string()));
        assert!(!g.contains(&"tools/apple/defs.bzl".to_string()));
        assert!(g.contains(&"tools/pipeline/defs.bzl".to_string()));
    }

    #[test]
    fn build_globs_lists_the_fixed_entries_and_never_all_of_tools() {
        let globs = build_globs(&Graph::default());
        for fixed in FIXED_ENTRIES.iter().chain(FIXED_TOOLS_ENTRIES) {
            assert!(
                globs.iter().any(|g| g == fixed),
                "missing fixed entry {fixed}: {globs:?}"
            );
        }
        let mut sorted = globs.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(globs, sorted);
        assert!(!globs.iter().any(|g| g == "tools/**"), "{globs:?}");

        // Every fixed tools/ entry is a path this tool can match exactly.
        for e in FIXED_TOOLS_ENTRIES {
            assert!(e.starts_with("tools/") && !e.starts_with('!'), "{e}");
            let inner = e.strip_suffix("/**").unwrap_or(e);
            assert!(!inner.contains('*'), "{e}: only <dir>/** or a file");
        }
    }

    #[test]
    fn the_fixed_tools_entries_cover_what_the_planner_leaves_to_this_job() {
        // tools/bazel is not global for the presubmit planner because this
        // job runs it on macOS: the filter must keep it.
        assert!(filter_matches(
            &build_globs(&Graph::default()),
            "tools/bazel"
        ));
        // A toolchain or platform change reaches every Mac build.
        for p in [
            "tools/toolchains/BUILD",
            "tools/platforms/BUILD",
            "tools/preset.bazelrc",
            "tools/remote.bazelrc",
            "tools/downloader.cfg",
        ] {
            assert!(filter_matches(&build_globs(&Graph::default()), p), "{p}");
        }
    }

    #[test]
    fn parses_targets_only_from_macos_build_and_stops_at_double_dash() {
        let targets = parse_macos_build_targets(SAMPLE_JOB, &JOB_FILTER).unwrap();
        assert_eq!(
            targets,
            vec![
                "//apps/desktop/vitruvian-code/...",
                "//apps/desktop/vitruvian-code/macos:VitruvianCode",
                "//apps/desktop/vitruvian-code/macos:VitruvianCodeTests",
                "//apps/mobile/vitruvian-remote/macmenu:VitruvianRemote",
                "//apps/desktop/vitruvian-atrium:VitruvianAtrium",
                "//tools/desktop-package:package-desktop_test",
                "//apps/desktop/vitruvian-speaker:publish",
            ]
        );

        let with_run_arg = "\
jobs:
  macos-build:
    steps:
      - run: bazel run //apps/desktop/vitruvian-speaker:publish -- //not/a/target:x
  build-macos:
    steps: []
";
        assert_eq!(
            parse_macos_build_targets(with_run_arg, &JOB_FILTER).unwrap(),
            vec!["//apps/desktop/vitruvian-speaker:publish"]
        );
    }

    #[test]
    fn the_speaker_filter_reads_only_the_steps_its_input_gates() {
        assert_eq!(
            parse_macos_build_targets(SAMPLE_JOB, &SPEAKER_FILTER).unwrap(),
            vec![
                "//tools/desktop-package:package-desktop_test",
                "//apps/desktop/vitruvian-speaker:publish",
            ]
        );
        // A job that gates nothing on the input has no such filter to write.
        let ungated = SAMPLE_JOB.replace("inputs.speaker", "inputs.other");
        let err = parse_macos_build_targets(&ungated, &SPEAKER_FILTER).unwrap_err();
        assert!(err.contains("if: inputs.speaker"), "{err}");
    }

    #[test]
    fn each_filter_gets_its_own_paths() {
        let tf = TempFile::new("ci.yaml", SAMPLE_CI);
        let wf = tf.path.to_string_lossy().into_owned();
        assert_eq!(run_mode(&wf, "--write", &mut sample_fake()).0, 0);
        let written = fs::read_to_string(&tf.path).unwrap();
        let job = extract_marker_entries(&written, &JOB_FILTER).unwrap();
        let speaker = extract_marker_entries(&written, &SPEAKER_FILTER).unwrap();
        for (path, starts_job, runs_speaker) in [
            ("packages/sentry-lite/BUILD", true, false),
            ("apps/desktop/vitruvian-code/macos/BUILD", true, false),
            ("packages/colab-gpu/BUILD", false, true),
            ("tools/desktop-package/BUILD", true, true),
            // The Xcode pin, the module graph and the job itself reach both.
            (".xcode-version", true, true),
            ("MODULE.bazel", true, true),
            (".github/workflows/_macos-build.yaml", true, true),
            // Editing another job of ci.yaml starts no Mac.
            (".github/workflows/ci.yaml", false, false),
        ] {
            assert_eq!(filter_matches(&job, path), starts_job, "{path}: {job:?}");
            assert_eq!(
                filter_matches(&speaker, path),
                runs_speaker,
                "{path}: {speaker:?}"
            );
        }

        // --check reads both: drift in the second fails and is named.
        assert_eq!(run_mode(&wf, "--check", &mut sample_fake()).0, 0);
        let drifted = written.replace("              - 'packages/colab-gpu/**'\n", "");
        assert_ne!(drifted, written);
        fs::write(&tf.path, drifted).unwrap();
        let (code, _, err) = run_mode(&wf, "--check", &mut sample_fake());
        assert_eq!(code, 1);
        assert!(err.contains("macos-speaker-paths in"), "{err}");
        assert!(err.contains("missing: packages/colab-gpu/**"), "{err}");
    }

    /// The real workflows: the Speaker steps are left out only on a sure "no"
    /// from the filter, never because its answer is missing.
    #[test]
    fn ci_yaml_leaves_speaker_out_only_on_an_explicit_no() {
        let ci = fs::read_to_string(DEFAULT_WORKFLOW).unwrap();
        let job = fs::read_to_string(DEFAULT_JOB_WORKFLOW).unwrap();
        for line in [
            "      speaker: ${{ steps.changes.outputs.speaker }}",
            "    uses: ./.github/workflows/_macos-build.yaml",
            "      speaker: ${{ needs.detect-macos.outputs.speaker != 'false' }}",
        ] {
            assert_eq!(ci.lines().filter(|l| *l == line).count(), 1, "{line}");
        }
        let speaker = parse_macos_build_targets(&job, &SPEAKER_FILTER).unwrap();
        for t in parse_macos_build_targets(&job, &JOB_FILTER).unwrap() {
            if t.starts_with("//apps/desktop/vitruvian-speaker") {
                assert!(speaker.contains(&t), "{t} runs whatever changed");
            }
        }
    }

    #[test]
    fn rewrite_marker_block_is_idempotent_and_preserves_surrounding_comments() {
        let globs = build_globs(&graph(
            &["packages/swift/SentryLite"],
            &["tools/apple"],
            &[],
        ));
        let once = rewrite_marker_block(SAMPLE_CI, &JOB_FILTER, &globs).unwrap();
        assert!(once.contains("# Explanatory comment kept outside markers."));
        assert!(!once.contains("stale/entry/**"));
        assert!(once.contains("\n              - 'packages/swift/SentryLite/**'\n"));
        assert!(once.contains("\n              - 'tools/apple/**'\n"));

        let twice = rewrite_marker_block(&once, &JOB_FILTER, &globs).unwrap();
        assert_eq!(once, twice);

        assert!(rewrite_marker_block("no markers here", &JOB_FILTER, &globs).is_err());
    }

    #[test]
    fn atrium_drops_only_its_unit_home() {
        let mut fake = sample_fake();
        let targets = parse_macos_build_targets(SAMPLE_JOB, &JOB_FILTER).unwrap();
        let g = collect_graph(&targets, &mut |a: &[String]| fake.answer(a)).unwrap();
        let globs = build_globs(&g);

        // The package query leaves Atrium out; the deps and buildfiles
        // queries keep it, for its tools/ paths.
        let pkg_q = fake
            .calls
            .iter()
            .find(|c| c[0] == "--output=package" && c[1].contains("buildfiles"))
            .unwrap();
        assert!(!pkg_q[1].contains("vitruvian-atrium"), "{pkg_q:?}");
        let label_q = fake
            .calls
            .iter()
            .find(|c| c[0] == "--output=label")
            .unwrap();
        assert!(label_q[1].contains("//apps/desktop/vitruvian-atrium:VitruvianAtrium"));

        // An edit to Atrium itself (its unit's home package) does not start
        // macos-build: the vitruvian-atrium-macos unit builds it.
        for p in [
            "apps/desktop/vitruvian-atrium/Sources/VitruvianAtrium/App.swift",
            "apps/desktop/vitruvian-atrium/BUILD",
            "apps/desktop/vitruvian-atrium/bazel/sources.bzl",
        ] {
            assert!(!filter_matches(&globs, p), "{p}: {globs:?}");
        }
        // A package Atrium depends on outside its unit's home stays: the
        // planner wakes the unit for it only with a current rdeps map.
        assert!(
            filter_matches(&globs, "packages/atrium-only/Sources/x.swift"),
            "{globs:?}"
        );
        // Its toolchain and build-rule surface does.
        for p in [
            ".xcode-version",
            ".github/actions/select-xcode/action.yaml",
            "MODULE.bazel",
            "MODULE.bazel.lock",
            "tools/toolchains/BUILD",
            "tools/delivery/defs.bzl",
            "tools/delivery/BUILD",
            "tools/apple/defs.bzl",
        ] {
            assert!(filter_matches(&globs, p), "{p}: {globs:?}");
        }
        // A package the other targets share stays in.
        assert!(filter_matches(
            &globs,
            "packages/sentry-lite/Sources/a.swift"
        ));
        // Only the loaded files of a buildfiles-only tools/ package, not the
        // rest of it (tools/pipeline/plan is the presubmit planner).
        assert!(filter_matches(&globs, "tools/pipeline/defs.bzl"));
        assert!(!filter_matches(&globs, "tools/pipeline/plan/src/gates.rs"));
        // An unrelated tools/ change does not start it.
        for p in [
            "tools/ci/src/macos_paths/lib.rs",
            "tools/agent-app/src/main.rs",
            "tools/lint/BUILD",
        ] {
            assert!(!filter_matches(&globs, p), "{p}");
        }
    }

    #[test]
    fn a_unit_covered_dependency_outside_the_unit_home_stays() {
        // The unit's homes are its own package and the packages its
        // test_targets name; everything else Atrium depends on stays, a
        // subpackage of the home included (the live planner matches homes
        // exactly).
        let mut fake = sample_fake();
        fake.meta = ATRIUM_UNIT_META.replace(
            "\\\":unit_tests\\\"",
            "\\\":unit_tests\\\",\\n    \\\"//packages/peripherals:PeripheralsTests\\\"",
        );
        assert!(
            fake.meta
                .contains("//packages/peripherals:PeripheralsTests"),
            "{}",
            fake.meta
        );
        fake.covered.extend(lines(&[
            "packages/peripherals",
            "packages/mcp-server",
            "apps/desktop/vitruvian-atrium/sub",
        ]));
        let targets = parse_macos_build_targets(SAMPLE_JOB, &JOB_FILTER).unwrap();
        let g = collect_graph(&targets, &mut |a: &[String]| fake.answer(a)).unwrap();
        let globs = build_globs(&g);
        for p in [
            "packages/mcp-server/Sources/MCPServerKit/MCPToolServer.swift",
            "packages/atrium-only/BUILD",
            "apps/desktop/vitruvian-atrium/sub/x.swift",
        ] {
            assert!(filter_matches(&globs, p), "{p}: {globs:?}");
        }
        // A home named by a test_target leaves like the unit's own package.
        for p in [
            "packages/peripherals/Sources/GravaStarCLI/CLI.swift",
            "apps/desktop/vitruvian-atrium/Sources/App.swift",
        ] {
            assert!(!filter_matches(&globs, p), "{p}: {globs:?}");
        }
    }

    #[test]
    fn a_unit_in_another_package_is_refused() {
        let tf = TempFile::new("ci.yaml", SAMPLE_CI);
        let wf = tf.path.to_string_lossy().into_owned();
        let mut fake = sample_fake();
        fake.meta =
            ATRIUM_UNIT_META.replace("apps/desktop/vitruvian-atrium", "apps/desktop/elsewhere");
        let (code, _, err) = run_mode(&wf, "--write", &mut fake);
        assert_eq!(code, 1);
        assert!(err.contains("UNIT_COVERED_TARGETS"), "{err}");
    }

    #[test]
    fn a_unit_covered_target_without_its_unit_is_refused() {
        let tf = TempFile::new("ci.yaml", SAMPLE_CI);
        let wf = tf.path.to_string_lossy().into_owned();
        for meta in [
            // No such unit.
            "",
            // A Linux unit does not build a Mac app.
            ATRIUM_UNIT_META
                .replace("xcode-27", "ubuntu-26.04")
                .as_str(),
            // A unit that no longer lists the app.
            ATRIUM_UNIT_META
                .replace(":VitruvianAtrium", ":unit_tests_only")
                .as_str(),
        ] {
            let mut fake = sample_fake();
            fake.meta = meta.to_string();
            let (code, _, err) = run_mode(&wf, "--write", &mut fake);
            assert_eq!(code, 1, "{meta}");
            assert!(err.contains("UNIT_COVERED_TARGETS"), "{err}");
            assert_eq!(fs::read_to_string(&tf.path).unwrap(), SAMPLE_CI);
        }
    }

    #[test]
    fn the_real_unit_query_names_the_metadata_target() {
        assert_eq!(
            unit_meta_query("apps/desktop/vitruvian-atrium", "vitruvian-atrium-macos"),
            "attr(name, \"^vitruvian-atrium-macos\\.pipeline_meta$\", //apps/desktop/vitruvian-atrium:*)"
        );
    }

    #[test]
    fn write_then_check_passes_and_drift_fails_with_fix_command() {
        let tf = TempFile::new("ci.yaml", SAMPLE_CI);
        let wf = tf.path.to_string_lossy().into_owned();

        // Initial check fails because committed block has stale/entry/**.
        let (code, _, err) = run_mode(&wf, "--check", &mut sample_fake());
        assert_eq!(code, 1);
        assert!(err.contains(FIX_COMMAND), "missing fix command: {err}");

        // --write updates the file.
        let (code, _, err) = run_mode(&wf, "--write", &mut sample_fake());
        assert_eq!(code, 0, "stderr: {err}");
        let written = fs::read_to_string(&tf.path).unwrap();

        // --write a second time leaves bytes unchanged.
        assert_eq!(run_mode(&wf, "--write", &mut sample_fake()).0, 0);
        assert_eq!(written, fs::read_to_string(&tf.path).unwrap());

        // --check now passes.
        let (code, _, err) = run_mode(&wf, "--check", &mut sample_fake());
        assert_eq!(code, 0, "stderr: {err}");

        // Removing a generated line causes --check to fail and print FIX_COMMAND.
        let drifted = written.replace("              - 'packages/sentry-lite/**'\n", "");
        assert_ne!(drifted, written);
        fs::write(&tf.path, drifted).unwrap();
        let (code, _, err) = run_mode(&wf, "--check", &mut sample_fake());
        assert_eq!(code, 1);
        assert!(err.contains("missing: packages/sentry-lite/**"), "{err}");
        assert!(err.contains(FIX_COMMAND), "missing fix command: {err}");
    }

    #[test]
    fn check_fails_when_a_loaded_tools_file_is_not_covered() {
        let tf = TempFile::new("ci.yaml", SAMPLE_CI);
        let wf = tf.path.to_string_lossy().into_owned();
        assert_eq!(run_mode(&wf, "--write", &mut sample_fake()).0, 0);
        let written = fs::read_to_string(&tf.path).unwrap();
        assert_eq!(run_mode(&wf, "--check", &mut sample_fake()).0, 0);

        // A new .bzl load the committed filter does not list: the targets'
        // BUILD files now load tools/lint/defs.bzl.
        let mut fake = sample_fake();
        fake.files.push("//tools/lint:defs.bzl".to_string());
        let (code, _, err) = run_mode(&wf, "--check", &mut fake);
        assert_eq!(code, 1);
        assert!(
            err.contains("uncovered tools/ path: tools/lint/defs.bzl"),
            "{err}"
        );

        // A new tools/ package dependency, likewise.
        let mut fake = sample_fake();
        fake.deps.push("tools/sync-downloads".to_string());
        let (code, _, err) = run_mode(&wf, "--check", &mut fake);
        assert_eq!(code, 1);
        assert!(
            err.contains("uncovered tools/ path: tools/sync-downloads/BUILD"),
            "{err}"
        );

        // A hand-removed loaded file fails as uncovered, not just missing.
        let dropped = written.replace("              - 'tools/pipeline/defs.bzl'\n", "");
        assert_ne!(dropped, written);
        fs::write(&tf.path, dropped).unwrap();
        let (code, _, err) = run_mode(&wf, "--check", &mut sample_fake());
        assert_eq!(code, 1);
        assert!(
            err.contains("uncovered tools/ path: tools/pipeline/defs.bzl"),
            "{err}"
        );
    }

    #[test]
    fn only_a_covered_unused_toolchain_is_excluded() {
        let g = graph(
            &["apps/desktop/vitruvian-code/macos"],
            &["tools/apple"],
            &[],
        );
        let ex = build_excludes(&g, &build_globs(&g));
        // Kotlin sits inside tools/toolchains/** and no target uses it.
        assert_eq!(ex, vec!["!tools/toolchains/kotlin/**".to_string()]);
        // An inert tool needs no '!' entry: nothing includes it.
        assert!(!ex.iter().any(|e| e == "!tools/agent-app/**"), "{ex:?}");
        // Every exclude names a path the planner calls not global.
        for e in &ex {
            let p = e.strip_prefix('!').unwrap();
            let sample = match p.strip_suffix("**") {
                Some(dir) => format!("{dir}file"),
                None => p.to_string(),
            };
            assert!(!plan::check_global_impact(&[sample.clone()]).0, "{sample}");
        }
    }

    #[test]
    fn a_tools_path_the_mac_targets_reach_is_never_excluded() {
        let g = graph(&[], &["tools/apple", "@@rules_kotlin+//kotlin"], &[]);
        let ex = build_excludes(&g, &build_globs(&g));
        assert!(
            !ex.iter().any(|e| e == "!tools/toolchains/kotlin/**"),
            "{ex:?}"
        );
        let g = graph(&[], &["tools/toolchains/kotlin"], &[]);
        let ex = build_excludes(&g, &build_globs(&g));
        assert!(
            !ex.iter().any(|e| e == "!tools/toolchains/kotlin/**"),
            "{ex:?}"
        );
    }

    #[test]
    fn written_block_lists_the_excludes_after_the_includes() {
        let tf = TempFile::new("ci.yaml", SAMPLE_CI);
        let wf = tf.path.to_string_lossy().into_owned();
        let (code, _, err) = run_mode(&wf, "--write", &mut sample_fake());
        assert_eq!(code, 0, "{err}");
        let entries =
            extract_marker_entries(&fs::read_to_string(&tf.path).unwrap(), &JOB_FILTER).unwrap();
        assert!(!entries.iter().any(|e| e == "tools/**"), "{entries:?}");
        let first_exclude = entries.iter().position(|e| e.starts_with('!')).unwrap();
        assert!(entries[first_exclude..].iter().all(|e| e.starts_with('!')));
        assert!(entries[..first_exclude].iter().all(|e| !e.starts_with('!')));
        assert!(entries.iter().any(|e| e == "!tools/toolchains/kotlin/**"));
    }

    #[test]
    fn check_allows_fewer_excludes_but_never_an_unsafe_one() {
        let tf = TempFile::new("ci.yaml", SAMPLE_CI);
        let wf = tf.path.to_string_lossy().into_owned();
        assert_eq!(run_mode(&wf, "--write", &mut sample_fake()).0, 0);
        let written = fs::read_to_string(&tf.path).unwrap();
        let kotlin = "              - '!tools/toolchains/kotlin/**'\n";

        // Dropping an exclude only skips less: still valid.
        let fewer = written.replace(kotlin, "");
        assert_ne!(fewer, written);
        fs::write(&tf.path, &fewer).unwrap();
        let (code, _, err) = run_mode(&wf, "--check", &mut sample_fake());
        assert_eq!(code, 0, "{err}");

        // Excluding a path the targets reach is refused, and reported as
        // uncovered too.
        let unsafe_ex = written.replace(
            kotlin,
            &format!("{kotlin}              - '!tools/apple/**'\n"),
        );
        fs::write(&tf.path, &unsafe_ex).unwrap();
        let (code, _, err) = run_mode(&wf, "--check", &mut sample_fake());
        assert_eq!(code, 1);
        assert!(err.contains("unsafe exclude: !tools/apple/**"), "{err}");
        assert!(
            err.contains("uncovered tools/ path: tools/apple/BUILD"),
            "{err}"
        );

        // An inert tool's exclude, left over from when the filter held all
        // of tools/, is harmless but named for removal.
        let stale = written.replace(
            kotlin,
            &format!("              - '!tools/agent-app/**'\n{kotlin}"),
        );
        fs::write(&tf.path, &stale).unwrap();
        let (code, _, err) = run_mode(&wf, "--check", &mut sample_fake());
        assert_eq!(code, 1);
        assert!(
            err.contains("unneeded exclude: !tools/agent-app/**"),
            "{err}"
        );

        // Excludes without the quantifier that honours them are refused:
        // under the default quantifier a '!' entry matches every other file.
        let no_q = written.replace("          predicate-quantifier: 'some-with-excludes'\n", "");
        assert_ne!(no_q, written);
        fs::write(&tf.path, &no_q).unwrap();
        let (code, _, err) = run_mode(&wf, "--check", &mut sample_fake());
        assert_eq!(code, 1);
        assert!(
            err.contains("predicate-quantifier: 'some-with-excludes'"),
            "{err}"
        );
    }

    #[test]
    fn the_query_counts_the_macro_files_the_targets_load() {
        // deps() lists no .bzl loads; a macro the Mac targets load
        // (//tools/pipeline:defs.bzl) must be in the filter.
        let expr = query_expression(&["//a:b".to_string(), "//c:d".to_string()]);
        assert_eq!(
            expr,
            "deps(set(//a:b //c:d)) + buildfiles(deps(set(//a:b //c:d)))"
        );
    }
}
