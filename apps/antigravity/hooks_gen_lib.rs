// Copyright (c) 2026 VitruvianSoftware
//
// SPDX-License-Identifier: MIT

//! Generates and drift-checks the shared Antigravity plugin hook files.
//!
//! Each Antigravity plugin installs standalone and compiles `hooks/src/*.rs`
//! on the user's machine with bare `rustc` (`hooks/rust-hook.sh`), so the
//! shared launcher and the JSON helper must be checked in inside every plugin
//! that uses them. This library keeps all copies generated from single sources
//! of truth under `apps/antigravity/`.
//!
//! The launcher's test (`apps/antigravity/hook_rust_hook_test.sh`) is not
//! copied: it only runs under Bazel, so every plugin's `:rust_hook_test` runs
//! the one canonical script against its own folder.
//!
//! The same holds for the sidecar panels' JavaScript: every plugin's
//! `sidecars/panel/main.mjs` runs on the user's Node.js and imports its shared
//! OpenUI runtime and server runtime from `sidecars/panel/lib/`, so those are
//! generated too (the OpenUI one from `packages/openui`).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub const GENERATOR_TARGET: &str = "//apps/antigravity:hooks-gen";

pub const ALL_PLUGINS: [&str; 9] = [
    "ext-marketplace",
    "gh-watch",
    "hookify",
    "live-context",
    "ralph-loop",
    "receipts-report",
    "savvy-fleet",
    "security-guidance",
    "worktree-band",
];

pub const JSON_HELPER_PLUGINS: [&str; 4] =
    ["hookify", "live-context", "ralph-loop", "security-guidance"];

/// Plugins whose sidecar panel imports `lib/sidecar-runtime.mjs`: every hook
/// plugin plus vitruvian-orchestrator, which has a panel but no hooks/.
pub const SIDECAR_RUNTIME_PLUGINS: [&str; 10] = [
    "ext-marketplace",
    "gh-watch",
    "hookify",
    "live-context",
    "ralph-loop",
    "receipts-report",
    "savvy-fleet",
    "security-guidance",
    "worktree-band",
    "vitruvian-orchestrator",
];

pub const SIDECAR_RUNTIME_REL: &str = "sidecars/panel/lib/sidecar-runtime.mjs";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Rust,
    Js,
    Shell,
}

impl FileKind {
    pub const fn is_executable(self) -> bool {
        matches!(self, Self::Shell)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeneratedGroup {
    pub source: &'static str,
    pub plugin_rel_path: &'static str,
    pub kind: FileKind,
    pub plugins: &'static [&'static str],
}

pub const GROUPS: [GeneratedGroup; 4] = [
    GeneratedGroup {
        source: "apps/antigravity/hook_json_helper.rs",
        plugin_rel_path: "hooks/src/json.rs",
        kind: FileKind::Rust,
        plugins: &JSON_HELPER_PLUGINS,
    },
    GeneratedGroup {
        source: "apps/antigravity/hook_rust_hook.sh",
        plugin_rel_path: "hooks/rust-hook.sh",
        kind: FileKind::Shell,
        plugins: &ALL_PLUGINS,
    },
    GeneratedGroup {
        source: "packages/openui/js/openui-runtime.mjs",
        plugin_rel_path: "sidecars/panel/lib/openui-runtime.mjs",
        kind: FileKind::Js,
        plugins: &ALL_PLUGINS,
    },
    GeneratedGroup {
        source: "apps/antigravity/sidecar_runtime.mjs",
        plugin_rel_path: SIDECAR_RUNTIME_REL,
        kind: FileKind::Js,
        plugins: &SIDECAR_RUNTIME_PLUGINS,
    },
];

/// Plugin files the generator used to write and no longer does. A leftover
/// copy would ship in the plugin unused, so the check reports it.
pub const RETIRED_PLUGIN_FILES: [&str; 1] = ["hooks/rust-hook_test.sh"];

pub fn retired_file_message(rel: &str) -> String {
    format!(
        "{rel} is no longer generated (each plugin's :rust_hook_test runs //apps/antigravity:hook_rust_hook_test.sh); delete it"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Check,
    Write,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedOutput {
    pub rel_path: String,
    pub content: String,
    pub executable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    pub missing: Vec<String>,
    pub different: Vec<String>,
    pub unlisted: Vec<String>,
    pub unchanged: usize,
}

impl Diff {
    pub fn is_clean(&self) -> bool {
        self.missing.is_empty() && self.different.is_empty() && self.unlisted.is_empty()
    }
}

pub fn total_outputs() -> usize {
    GROUPS.iter().map(|g| g.plugins.len()).sum()
}

pub fn output_path(plugin: &str, plugin_rel_path: &str) -> String {
    format!("apps/antigravity/plugins/{plugin}/{plugin_rel_path}")
}

pub fn generated_header(source: &str, kind: FileKind) -> String {
    let comment = match kind {
        FileKind::Rust | FileKind::Js => "//",
        FileKind::Shell => "#",
    };
    format!(
        "{comment} Generated from {source} by {GENERATOR_TARGET}. Do not edit; run `bazel run {GENERATOR_TARGET} -- --write`."
    )
}

/// Inserts the generated-file header into `source`.
///
/// Rust and JS sources receive the header on line 1; shell sources keep their `#!`
/// shebang on line 1 and receive the header on line 2.
pub fn render(source: &str, source_path: &str, kind: FileKind) -> Result<String, String> {
    let header = generated_header(source_path, kind);
    match kind {
        FileKind::Rust | FileKind::Js => Ok(format!("{header}\n\n{source}")),
        FileKind::Shell => {
            let Some((first_line, rest)) = source.split_once('\n') else {
                return Err(format!(
                    "{source_path}: shell source must start with a #! shebang line"
                ));
            };
            if !first_line.starts_with("#!") {
                return Err(format!("{source_path}: line 1 must be a #! shebang"));
            }
            Ok(format!("{first_line}\n{header}\n{rest}"))
        }
    }
}

#[cfg(unix)]
fn has_owner_exec(path: &Path) -> Result<bool, std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path)?.permissions().mode();
    Ok(mode & 0o100 != 0)
}

#[cfg(not(unix))]
fn has_owner_exec(_path: &Path) -> Result<bool, std::io::Error> {
    Ok(true)
}

#[cfg(unix)]
fn ensure_executable(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms)
}

#[cfg(not(unix))]
fn ensure_executable(_path: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

pub fn missing_generated_file_message(rel: &str) -> String {
    format!("generated file {rel} is missing; run bazel run {GENERATOR_TARGET} -- --write")
}

pub fn read_generated_file(path: &Path, rel: &str) -> Result<String, String> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(contents),
        Err(e) if e.kind() == ErrorKind::NotFound => Err(missing_generated_file_message(rel)),
        Err(e) => Err(format!("failed to read generated file {rel}: {e}")),
    }
}

fn parse_plugin_file(path: &str) -> Option<(&str, &str)> {
    let rest = if let Some(r) = path.strip_prefix("apps/antigravity/plugins/") {
        r
    } else if let Some(idx) = path.find("/apps/antigravity/plugins/") {
        &path[idx + "/apps/antigravity/plugins/".len()..]
    } else if let Some(r) = path.strip_prefix("plugins/") {
        r
    } else {
        return None;
    };
    let (plugin, rel) = rest.split_once('/')?;
    if plugin.is_empty() || rel.is_empty() {
        return None;
    }
    Some((plugin, rel))
}

pub fn unlisted_plugin_message(
    plugin: &str,
    found_files: &[String],
    has_json_helper: bool,
) -> String {
    let mut files = found_files.to_vec();
    files.sort();
    files.dedup();
    let files_list = files.join(", ");
    if has_json_helper {
        format!(
            "unlisted plugin \"{plugin}\" carries generated hook file(s) ({files_list}); add \"{plugin}\" to PLUGINS in apps/antigravity/BUILD and to ALL_PLUGINS in apps/antigravity/hooks_gen_lib.rs and to JSON_HELPER_PLUGINS in apps/antigravity/hooks_gen_lib.rs"
        )
    } else {
        format!(
            "unlisted plugin \"{plugin}\" carries generated hook file(s) ({files_list}); add \"{plugin}\" to PLUGINS in apps/antigravity/BUILD and to ALL_PLUGINS in apps/antigravity/hooks_gen_lib.rs"
        )
    }
}

pub fn unlisted_json_helper_message(plugin: &str) -> String {
    format!(
        "plugin \"{plugin}\" carries hooks/src/json.rs; add \"{plugin}\" to JSON_HELPER_PLUGINS in apps/antigravity/hooks_gen_lib.rs"
    )
}

pub fn unlisted_sidecar_runtime_message(plugin: &str) -> String {
    format!(
        "plugin \"{plugin}\" carries {SIDECAR_RUNTIME_REL}; add \"{plugin}\" to SIDECAR_RUNTIME_PLUGINS in apps/antigravity/hooks_gen_lib.rs"
    )
}

/// The error for a plugin carrying generated files (`files`, plugin-relative)
/// that the generator does not manage for it, if any.
fn unlisted_files_message(plugin: &str, files: &[String]) -> Option<String> {
    let json_rel = GROUPS[0].plugin_rel_path;
    let has_json = files.iter().any(|r| r == json_rel);
    let has_hook_files = files.iter().any(|r| r != SIDECAR_RUNTIME_REL);
    let has_runtime = files.iter().any(|r| r == SIDECAR_RUNTIME_REL);
    if has_hook_files && !ALL_PLUGINS.contains(&plugin) {
        Some(unlisted_plugin_message(plugin, files, has_json))
    } else if has_json && !JSON_HELPER_PLUGINS.contains(&plugin) {
        Some(unlisted_json_helper_message(plugin))
    } else if has_runtime && !SIDECAR_RUNTIME_PLUGINS.contains(&plugin) {
        Some(unlisted_sidecar_runtime_message(plugin))
    } else {
        None
    }
}

pub fn unlisted_subpackage_message(plugin: &str) -> String {
    format!(
        "unlisted plugin subpackage \"{plugin}\" (has its own BUILD file, so Bazel cannot inspect its hooks/); if it carries hooks, add \"{plugin}\" to PLUGINS in apps/antigravity/BUILD and to ALL_PLUGINS in apps/antigravity/hooks_gen_lib.rs (and to JSON_HELPER_PLUGINS if hooks/src/json.rs is present); if it has no hooks, add \"{plugin}\" to NO_HOOK_PLUGINS in apps/antigravity/BUILD"
    )
}

pub fn check_unlisted_bazel_plugins(
    unlisted_hook_files: &[&str],
    plugin_subpackages: &[&str],
    no_hook_plugins: &[&str],
) -> Vec<String> {
    let managed_all: HashSet<&str> = ALL_PLUGINS.iter().copied().collect();
    let generated_rels: HashSet<&str> = GROUPS.iter().map(|g| g.plugin_rel_path).collect();

    let mut errors = Vec::new();
    let mut by_plugin: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for path in unlisted_hook_files {
        match parse_plugin_file(path) {
            Some((plugin, rel)) => {
                if generated_rels.contains(rel) {
                    by_plugin.entry(plugin).or_default().push(rel.to_string());
                }
            }
            None => errors.push(format!("unrecognized unlisted hook file path: {path}")),
        }
    }

    for (plugin, files) in by_plugin {
        errors.extend(unlisted_files_message(plugin, &files));
    }

    let mut no_hook_set: HashSet<&str> = HashSet::new();
    for &plugin in no_hook_plugins {
        no_hook_set.insert(plugin);
        if managed_all.contains(plugin) {
            errors.push(format!(
                "plugin \"{plugin}\" is listed in both ALL_PLUGINS and NO_HOOK_PLUGINS; remove it from NO_HOOK_PLUGINS in apps/antigravity/BUILD"
            ));
        }
    }

    let mut subpkgs: Vec<&str> = plugin_subpackages.to_vec();
    subpkgs.sort_unstable();
    subpkgs.dedup();
    for plugin in subpkgs {
        if !managed_all.contains(plugin) && !no_hook_set.contains(plugin) {
            errors.push(unlisted_subpackage_message(plugin));
        }
    }

    errors
}

fn find_unlisted_plugins_on_disk(repo_root: &Path) -> Result<Vec<String>, String> {
    let plugins_dir = repo_root.join("apps/antigravity/plugins");
    let entries = match fs::read_dir(&plugins_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("failed to read {}: {e}", plugins_dir.display())),
    };

    let mut plugin_dirs = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read {}: {e}", plugins_dir.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|e| format!("failed to stat {}: {e}", entry.path().display()))?;
        if !file_type.is_dir() {
            continue;
        }
        if let Some(name) = entry.file_name().to_str() {
            plugin_dirs.push(name.to_string());
        }
    }
    plugin_dirs.sort();

    let mut unlisted = Vec::new();
    for plugin in plugin_dirs {
        let plugin_dir = plugins_dir.join(&plugin);
        let found: Vec<String> = GROUPS
            .iter()
            .filter(|g| plugin_dir.join(g.plugin_rel_path).exists())
            .map(|g| g.plugin_rel_path.to_string())
            .collect();
        unlisted.extend(unlisted_files_message(&plugin, &found));
        for retired in RETIRED_PLUGIN_FILES {
            if plugin_dir.join(retired).exists() {
                unlisted.push(retired_file_message(&output_path(&plugin, retired)));
            }
        }
    }

    Ok(unlisted)
}

/// Reads each canonical source under `repo_root`, renders the expected outputs,
/// and compares every target path (contents and executable bit) on disk.
pub fn check_in_root(repo_root: &Path) -> Result<(Vec<ExpectedOutput>, Diff), String> {
    let mut outputs = Vec::with_capacity(total_outputs());
    let mut missing = Vec::new();
    let mut different = Vec::new();
    let mut unchanged = 0usize;

    for group in GROUPS {
        let source_abs = repo_root.join(group.source);
        let source = fs::read_to_string(&source_abs)
            .map_err(|e| format!("failed to read {}: {e}", group.source))?;
        let expected = render(&source, group.source, group.kind)?;
        let executable = group.kind.is_executable();

        for plugin in group.plugins {
            let rel = output_path(plugin, group.plugin_rel_path);
            let path = repo_root.join(&rel);
            match fs::read_to_string(&path) {
                Ok(actual) => {
                    let exec_ok = if executable {
                        has_owner_exec(&path).map_err(|e| format!("failed to stat {rel}: {e}"))?
                    } else {
                        true
                    };
                    if actual == expected && exec_ok {
                        unchanged += 1;
                    } else {
                        different.push(rel.clone());
                    }
                }
                Err(e) if e.kind() == ErrorKind::NotFound => missing.push(rel.clone()),
                Err(e) => return Err(format!("failed to read {rel}: {e}")),
            }
            outputs.push(ExpectedOutput {
                rel_path: rel,
                content: expected.clone(),
                executable,
            });
        }
    }

    let unlisted = find_unlisted_plugins_on_disk(repo_root)?;

    Ok((
        outputs,
        Diff {
            missing,
            different,
            unlisted,
            unchanged,
        },
    ))
}

/// Runs `--check` or `--write` against `repo_root` and returns a process exit code.
pub fn run_in_workspace(repo_root: &Path, mode: Mode) -> i32 {
    let (outputs, diff) = match check_in_root(repo_root) {
        Ok(res) => res,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };

    match mode {
        Mode::Check => {
            if diff.is_clean() {
                println!(
                    "hooks-gen: all {} generated files up to date",
                    outputs.len()
                );
                0
            } else {
                for p in &diff.missing {
                    eprintln!("missing: {p}");
                }
                for p in &diff.different {
                    eprintln!("different: {p}");
                }
                for msg in &diff.unlisted {
                    eprintln!("unlisted: {msg}");
                }
                if !diff.missing.is_empty() || !diff.different.is_empty() {
                    eprintln!("run: bazel run {GENERATOR_TARGET} -- --write");
                }
                1
            }
        }
        Mode::Write => {
            let dirty: HashSet<&str> = diff
                .missing
                .iter()
                .chain(diff.different.iter())
                .map(String::as_str)
                .collect();
            let mut written = 0usize;
            for out in &outputs {
                if !dirty.contains(out.rel_path.as_str()) {
                    continue;
                }
                let full_path = repo_root.join(&out.rel_path);
                if let Some(parent) = full_path.parent() {
                    if let Err(e) = fs::create_dir_all(parent) {
                        eprintln!("error creating directory {}: {e}", parent.display());
                        return 1;
                    }
                }
                if let Err(e) = fs::write(&full_path, &out.content) {
                    eprintln!("error writing {}: {e}", out.rel_path);
                    return 1;
                }
                if out.executable {
                    if let Err(e) = ensure_executable(&full_path) {
                        eprintln!("error setting mode 0755 on {}: {e}", out.rel_path);
                        return 1;
                    }
                }
                written += 1;
            }
            println!("written {written}, unchanged {}", diff.unchanged);
            if !diff.unlisted.is_empty() {
                for msg in &diff.unlisted {
                    eprintln!("unlisted: {msg}");
                }
                return 1;
            }
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let id = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("hooks-gen-{label}-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn generated_copies_match_source_drift_test() {
        let conformance_files = std::env::var("CONFORMANCE_FILES")
            .expect("CONFORMANCE_FILES must be set by BUILD for hooks_drift_test");

        for group in GROUPS {
            let source = fs::read_to_string(group.source)
                .unwrap_or_else(|e| panic!("{} must exist in test runfiles: {e}", group.source));
            let expected = render(&source, group.source, group.kind)
                .unwrap_or_else(|e| panic!("render {}: {e}", group.source));

            for plugin in group.plugins {
                let rel = output_path(plugin, group.plugin_rel_path);
                let on_disk = read_generated_file(Path::new(&rel), &rel)
                    .unwrap_or_else(|msg| panic!("{msg}"));
                assert_eq!(
                    on_disk, expected,
                    "generated file {rel} drifted from {}; run `bazel run {GENERATOR_TARGET} -- --write`",
                    group.source
                );
            }

            let suffix = format!("/{}", group.plugin_rel_path);
            let discovered: Vec<&str> = conformance_files
                .split_whitespace()
                .filter(|p| p.ends_with(&suffix))
                .collect();
            for path in &discovered {
                assert!(
                    group.plugins.iter().any(|plugin| {
                        let out = output_path(plugin, group.plugin_rel_path);
                        *path == out || path.ends_with(&format!("/{out}"))
                    }),
                    "{}",
                    match parse_plugin_file(path) {
                        Some((plugin, rel))
                            if rel == GROUPS[0].plugin_rel_path
                                && ALL_PLUGINS.contains(&plugin) =>
                        {
                            unlisted_json_helper_message(plugin)
                        }
                        Some((plugin, rel)) if rel == SIDECAR_RUNTIME_REL => {
                            unlisted_sidecar_runtime_message(plugin)
                        }
                        Some((plugin, rel)) => unlisted_plugin_message(
                            plugin,
                            &[rel.to_string()],
                            rel == GROUPS[0].plugin_rel_path,
                        ),
                        None => format!(
                            "unmanaged plugin file {path}; add it to GROUPS in apps/antigravity/hooks_gen_lib.rs"
                        ),
                    }
                );
            }
            assert_eq!(
                discovered.len(),
                group.plugins.len(),
                "expected {} plugin {} files in CONFORMANCE_FILES, got {}: {discovered:?}",
                group.plugins.len(),
                group.plugin_rel_path,
                discovered.len()
            );
        }

        for retired in RETIRED_PLUGIN_FILES {
            let suffix = format!("/{retired}");
            let leftovers: Vec<&str> = conformance_files
                .split_whitespace()
                .filter(|p| p.ends_with(&suffix))
                .collect();
            assert!(
                leftovers.is_empty(),
                "{}",
                leftovers
                    .iter()
                    .map(|p| retired_file_message(p))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }

        let unlisted_env = std::env::var("UNLISTED_HOOK_FILES")
            .expect("UNLISTED_HOOK_FILES must be set by BUILD for hooks_drift_test");
        let subpackages_env = std::env::var("PLUGIN_SUBPACKAGES")
            .expect("PLUGIN_SUBPACKAGES must be set by BUILD for hooks_drift_test");
        let no_hook_env = std::env::var("NO_HOOK_PLUGINS")
            .expect("NO_HOOK_PLUGINS must be set by BUILD for hooks_drift_test");

        let unlisted_files: Vec<&str> = unlisted_env.split_whitespace().collect();
        let subpackages: Vec<&str> = subpackages_env.split_whitespace().collect();
        let no_hook_plugins: Vec<&str> = no_hook_env.split_whitespace().collect();
        let unlisted_errors =
            check_unlisted_bazel_plugins(&unlisted_files, &subpackages, &no_hook_plugins);
        assert!(unlisted_errors.is_empty(), "{}", unlisted_errors.join("\n"));
    }

    #[test]
    fn render_headers_are_deterministic_and_preserve_shebang() {
        let rust_sample = "// Copyright (c) 2026 VitruvianSoftware\npub fn hello() {}\n";
        let rust_first = render(rust_sample, "apps/antigravity/a.rs", FileKind::Rust).unwrap();
        let rust_second = render(rust_sample, "apps/antigravity/a.rs", FileKind::Rust).unwrap();
        assert_eq!(rust_first, rust_second);
        assert_eq!(
            rust_first,
            format!(
                "{}\n\n{rust_sample}",
                generated_header("apps/antigravity/a.rs", FileKind::Rust)
            )
        );

        let js_sample = "export const x = 1;\n";
        let js_first = render(
            js_sample,
            "packages/openui/js/openui-runtime.mjs",
            FileKind::Js,
        )
        .unwrap();
        assert_eq!(
            js_first,
            format!(
                "{}\n\n{js_sample}",
                generated_header("packages/openui/js/openui-runtime.mjs", FileKind::Js)
            )
        );

        let shell_sample = "#!/bin/sh\n# Copyright (c) 2026 VitruvianSoftware\necho ok\n";
        let shell_first = render(shell_sample, "apps/antigravity/a.sh", FileKind::Shell).unwrap();
        let shell_second = render(shell_sample, "apps/antigravity/a.sh", FileKind::Shell).unwrap();
        assert_eq!(shell_first, shell_second);
        let lines: Vec<&str> = shell_first.lines().collect();
        assert_eq!(lines[0], "#!/bin/sh");
        assert_eq!(
            lines[1],
            generated_header("apps/antigravity/a.sh", FileKind::Shell)
        );
        assert_eq!(lines[2], "# Copyright (c) 2026 VitruvianSoftware");
        assert_eq!(lines[3], "echo ok");

        assert!(render(
            "echo no shebang\n",
            "apps/antigravity/bad.sh",
            FileKind::Shell
        )
        .is_err());
    }

    #[test]
    fn check_and_write_detect_and_repair_drift() {
        let tmp = TempDirGuard::new("drift");
        let rust_sample = "// canonical\npub fn answer() -> i32 { 42 }\n";
        let sh_sample = "#!/bin/sh\n# canonical\necho ok\n";
        let js_sample = "// canonical js\nexport const answer = 42;\n";

        let samples = [
            (GROUPS[0].source, rust_sample),
            (GROUPS[1].source, sh_sample),
            (GROUPS[2].source, js_sample),
            (GROUPS[3].source, js_sample),
        ];
        for (src_rel, body) in samples {
            let p = tmp.0.join(src_rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, body).unwrap();
        }

        assert_eq!(run_in_workspace(&tmp.0, Mode::Check), 1);
        assert_eq!(run_in_workspace(&tmp.0, Mode::Write), 0);
        assert_eq!(run_in_workspace(&tmp.0, Mode::Check), 0);

        let json_out_rel = output_path(JSON_HELPER_PLUGINS[0], GROUPS[0].plugin_rel_path);
        let sh_out_rel = output_path(ALL_PLUGINS[0], GROUPS[1].plugin_rel_path);
        // A second plugin's launcher: its executable bit is dropped below.
        let mode_out_rel = output_path(ALL_PLUGINS[1], GROUPS[1].plugin_rel_path);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let sh_mode = fs::metadata(tmp.0.join(&sh_out_rel))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(sh_mode & 0o777, 0o755);

            let mut perms = fs::metadata(tmp.0.join(&mode_out_rel))
                .unwrap()
                .permissions();
            perms.set_mode(0o644);
            fs::set_permissions(tmp.0.join(&mode_out_rel), perms).unwrap();
        }

        let mut drifted_json = fs::read_to_string(tmp.0.join(&json_out_rel)).unwrap();
        drifted_json.push_str("// drifted\n");
        fs::write(tmp.0.join(&json_out_rel), drifted_json).unwrap();

        let mut drifted_sh = fs::read_to_string(tmp.0.join(&sh_out_rel)).unwrap();
        drifted_sh.push_str("# drifted\n");
        fs::write(tmp.0.join(&sh_out_rel), drifted_sh).unwrap();

        assert_eq!(run_in_workspace(&tmp.0, Mode::Check), 1);
        let (_, diff) = check_in_root(&tmp.0).unwrap();
        assert_eq!(diff.missing, Vec::<String>::new());
        assert_eq!(diff.unlisted, Vec::<String>::new());
        #[cfg(unix)]
        {
            assert_eq!(
                diff.different,
                vec![
                    json_out_rel.clone(),
                    sh_out_rel.clone(),
                    mode_out_rel.clone()
                ]
            );
            assert_eq!(diff.unchanged, total_outputs() - 3);
        }

        assert_eq!(run_in_workspace(&tmp.0, Mode::Write), 0);
        assert_eq!(run_in_workspace(&tmp.0, Mode::Check), 0);
        assert_eq!(
            fs::read_to_string(tmp.0.join(&sh_out_rel)).unwrap(),
            render(sh_sample, GROUPS[1].source, FileKind::Shell).unwrap()
        );
        #[cfg(unix)]
        {
            assert!(has_owner_exec(&tmp.0.join(&mode_out_rel)).unwrap());
        }
    }

    #[test]
    fn missing_generated_file_reports_path_and_fix() {
        let tmp = TempDirGuard::new("missing-msg");
        let rel = "apps/antigravity/plugins/hookify/hooks/src/json.rs";
        let missing_path = tmp.0.join(rel);
        let err = read_generated_file(&missing_path, rel).unwrap_err();
        assert_eq!(err, missing_generated_file_message(rel));
        assert_eq!(
            err,
            "generated file apps/antigravity/plugins/hookify/hooks/src/json.rs is missing; run bazel run //apps/antigravity:hooks-gen -- --write"
        );
    }

    #[test]
    fn unlisted_plugin_detection_covers_glob_subpackages_and_disk() {
        let mut all_subpkgs: Vec<&str> = ALL_PLUGINS.to_vec();
        all_subpkgs.push("vitruvian-orchestrator");

        // 1. Clean set
        assert_eq!(
            check_unlisted_bazel_plugins(&[], &all_subpkgs, &["vitruvian-orchestrator"]),
            Vec::<String>::new()
        );

        // 2. Unlisted non-subpackage plugin without json.rs
        let errs_scratch = check_unlisted_bazel_plugins(
            &["apps/antigravity/plugins/zz-scratch/hooks/rust-hook.sh"],
            &all_subpkgs,
            &["vitruvian-orchestrator"],
        );
        assert_eq!(errs_scratch.len(), 1);
        assert!(errs_scratch[0].contains("zz-scratch"), "{errs_scratch:?}");
        assert!(
            errs_scratch[0].contains(
                "add \"zz-scratch\" to PLUGINS in apps/antigravity/BUILD and to ALL_PLUGINS in apps/antigravity/hooks_gen_lib.rs"
            ),
            "{errs_scratch:?}"
        );
        assert!(
            !errs_scratch[0].contains("JSON_HELPER_PLUGINS"),
            "{errs_scratch:?}"
        );

        // 3. Unlisted non-subpackage plugin with json.rs
        let errs_json = check_unlisted_bazel_plugins(
            &[
                "apps/antigravity/plugins/zz-json/hooks/rust-hook.sh",
                "apps/antigravity/plugins/zz-json/hooks/src/json.rs",
            ],
            &all_subpkgs,
            &["vitruvian-orchestrator"],
        );
        assert_eq!(errs_json.len(), 1);
        assert!(errs_json[0].contains("zz-json"), "{errs_json:?}");
        assert!(errs_json[0].contains("PLUGINS"), "{errs_json:?}");
        assert!(errs_json[0].contains("ALL_PLUGINS"), "{errs_json:?}");
        assert!(
            errs_json[0].contains("JSON_HELPER_PLUGINS"),
            "{errs_json:?}"
        );

        // 4. Listed plugin carrying unlisted hooks/src/json.rs
        let errs_listed_json = check_unlisted_bazel_plugins(
            &["apps/antigravity/plugins/ext-marketplace/hooks/src/json.rs"],
            &all_subpkgs,
            &["vitruvian-orchestrator"],
        );
        assert_eq!(errs_listed_json.len(), 1);
        assert!(
            errs_listed_json[0].contains("JSON_HELPER_PLUGINS"),
            "{errs_listed_json:?}"
        );

        // 5. Unlisted subpackage
        let mut with_subpkg = all_subpkgs.clone();
        with_subpkg.push("zz-subpkg");
        let errs_subpkg =
            check_unlisted_bazel_plugins(&[], &with_subpkg, &["vitruvian-orchestrator"]);
        assert_eq!(errs_subpkg.len(), 1);
        assert!(errs_subpkg[0].contains("zz-subpkg"), "{errs_subpkg:?}");
        assert!(
            errs_subpkg[0].contains(
                "add \"zz-subpkg\" to PLUGINS in apps/antigravity/BUILD and to ALL_PLUGINS in apps/antigravity/hooks_gen_lib.rs"
            ),
            "{errs_subpkg:?}"
        );
        assert!(
            errs_subpkg[0].contains("JSON_HELPER_PLUGINS"),
            "{errs_subpkg:?}"
        );
        assert!(
            errs_subpkg[0].contains("NO_HOOK_PLUGINS"),
            "{errs_subpkg:?}"
        );

        // 6. Overlap between ALL_PLUGINS and NO_HOOK_PLUGINS
        let errs_overlap =
            check_unlisted_bazel_plugins(&[], &all_subpkgs, &["vitruvian-orchestrator", "hookify"]);
        assert_eq!(errs_overlap.len(), 1);
        assert!(errs_overlap[0].contains("hookify"), "{errs_overlap:?}");

        // 6b. The sidecar runtime is managed for vitruvian-orchestrator (a
        // no-hook plugin) but not for an unknown plugin.
        assert_eq!(
            check_unlisted_bazel_plugins(
                &["apps/antigravity/plugins/vitruvian-orchestrator/sidecars/panel/lib/sidecar-runtime.mjs"],
                &all_subpkgs,
                &["vitruvian-orchestrator"],
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            check_unlisted_bazel_plugins(
                &["apps/antigravity/plugins/zz-panel/sidecars/panel/lib/sidecar-runtime.mjs"],
                &all_subpkgs,
                &["vitruvian-orchestrator"],
            ),
            vec![unlisted_sidecar_runtime_message("zz-panel")]
        );
        // ...and hook files still need ALL_PLUGINS even for a runtime plugin.
        let errs_orch_hook = check_unlisted_bazel_plugins(
            &["apps/antigravity/plugins/vitruvian-orchestrator/hooks/rust-hook.sh"],
            &all_subpkgs,
            &["vitruvian-orchestrator"],
        );
        assert_eq!(errs_orch_hook.len(), 1);
        assert!(
            errs_orch_hook[0].contains("ALL_PLUGINS"),
            "{errs_orch_hook:?}"
        );

        // 7. On-disk discovery via check_in_root / run_in_workspace
        let tmp = TempDirGuard::new("disk-unlisted");
        let samples = [
            (
                GROUPS[0].source,
                "// canonical\npub fn answer() -> i32 { 42 }\n",
            ),
            (GROUPS[1].source, "#!/bin/sh\n# canonical\necho ok\n"),
            (
                GROUPS[2].source,
                "// canonical js\nexport const answer = 42;\n",
            ),
            (
                GROUPS[3].source,
                "// canonical js\nexport const answer = 42;\n",
            ),
        ];
        for (src_rel, body) in samples {
            let p = tmp.0.join(src_rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, body).unwrap();
        }
        assert_eq!(run_in_workspace(&tmp.0, Mode::Write), 0);

        let disk_sh = tmp
            .0
            .join("apps/antigravity/plugins/zz-disk/hooks/rust-hook.sh");
        let disk_json = tmp
            .0
            .join("apps/antigravity/plugins/zz-disk/hooks/src/json.rs");
        fs::create_dir_all(disk_json.parent().unwrap()).unwrap();
        fs::write(&disk_sh, "#!/bin/sh\n").unwrap();
        fs::write(&disk_json, "// json\n").unwrap();

        assert_eq!(run_in_workspace(&tmp.0, Mode::Check), 1);
        let (_, disk_diff) = check_in_root(&tmp.0).unwrap();
        assert_eq!(
            disk_diff.unlisted,
            vec![unlisted_plugin_message(
                "zz-disk",
                &[
                    "hooks/rust-hook.sh".to_string(),
                    "hooks/src/json.rs".to_string(),
                ],
                true,
            )]
        );
    }

    #[test]
    fn leftover_retired_file_is_reported() {
        let tmp = TempDirGuard::new("retired");
        for group in GROUPS {
            let p = tmp.0.join(group.source);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            let body = match group.kind {
                FileKind::Shell => "#!/bin/sh\necho ok\n",
                FileKind::Rust | FileKind::Js => "// canonical\n",
            };
            fs::write(&p, body).unwrap();
        }
        assert_eq!(run_in_workspace(&tmp.0, Mode::Write), 0);
        assert_eq!(run_in_workspace(&tmp.0, Mode::Check), 0);

        let leftover = output_path(ALL_PLUGINS[0], RETIRED_PLUGIN_FILES[0]);
        fs::write(tmp.0.join(&leftover), "#!/bin/sh\n").unwrap();

        let (_, diff) = check_in_root(&tmp.0).unwrap();
        assert_eq!(diff.unlisted, vec![retired_file_message(&leftover)]);
        assert_eq!(run_in_workspace(&tmp.0, Mode::Check), 1);
        assert_eq!(run_in_workspace(&tmp.0, Mode::Write), 1);
    }
}
