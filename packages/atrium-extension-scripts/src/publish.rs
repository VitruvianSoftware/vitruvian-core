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

//! The `:publish-tool` release packager every Vitruvian Atrium extension runs.
//!
//! It builds the extension's `:tool-folder`, zips the built folder as
//! `<AssetPrefix>-<version>-tool.zip`, writes its `.sha256`, and attaches both
//! to the GitHub Release named by `TAG`. Everything an extension changes is in
//! [`Extension`]; [`run`] is the whole program.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use vitruvian_pycompat::json;

/// What one extension's release looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extension {
    /// Bazel package holding `:tool-folder` and `vitruvian-tool.json`,
    /// e.g. `apps/extensions/atrium/vitruvian-hub`.
    pub package: &'static str,
    /// Release tag prefix stripped to get the version, e.g. `vitruvian-hub-v`.
    pub tag_prefix: &'static str,
    /// Folder under `bazel-bin/<package>/built/`, also the scratch folder's
    /// stem (`<folder>-dist`), e.g. `vitruvian-hub`.
    pub folder: &'static str,
    /// Release asset prefix: `<asset_prefix>-<version>-tool.zip`.
    pub asset_prefix: &'static str,
    /// Name in progress lines: `Packaging <display_name> extension v...`.
    pub display_name: &'static str,
    /// Extra `bazel build` flags before the target, e.g. `--config=macos-app`.
    pub build_flags: &'static [&'static str],
}

impl Extension {
    /// The version in a release tag; a tag without the prefix is used whole.
    pub fn derive_version(&self, tag: &str) -> String {
        tag.strip_prefix(self.tag_prefix).unwrap_or(tag).to_string()
    }

    /// `VERSION` wins, then the tag, then `vitruvian-tool.json`.
    pub fn resolve_version(
        &self,
        tag: &str,
        env_version: &str,
        tool_dir: &Path,
    ) -> Result<String, String> {
        if !env_version.is_empty() {
            return Ok(env_version.to_string());
        }
        if !tag.is_empty() {
            return Ok(self.derive_version(tag));
        }
        read_manifest_version(tool_dir)
    }

    /// The release asset's file name.
    pub fn asset_name(&self, version: &str) -> String {
        format!("{}-{}-tool.zip", self.asset_prefix, version)
    }

    /// Where `bazel build //<package>:tool-folder` leaves the folder.
    pub fn built_dir(&self, root: &Path) -> PathBuf {
        root.join("bazel-bin")
            .join(self.package)
            .join("built")
            .join(self.folder)
    }

    /// The `bazel build` arguments, in order.
    pub fn build_args(&self, buildbuddy_key: Option<&str>) -> Vec<String> {
        let mut args = vec!["build".to_string()];
        args.extend(self.build_flags.iter().map(|f| f.to_string()));
        if let Some(key) = buildbuddy_key {
            args.push("--config=remotecache-ci".to_string());
            args.push(format!("--remote_header=x-buildbuddy-api-key={key}"));
        }
        args.push(format!("//{}:tool-folder", self.package));
        args
    }

    /// The repository root above `tool_dir`: one level up per path
    /// component of [`Extension::package`].
    pub fn root_from_tool_dir(&self, tool_dir: &Path) -> PathBuf {
        let depth = self.package.split('/').filter(|c| !c.is_empty()).count();
        tool_dir
            .ancestors()
            .nth(depth)
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

/// `--dry-run` is the only flag; `args[0]` is the program name.
pub fn parse_args(args: &[String]) -> Result<bool, String> {
    let mut dry_run = false;
    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            other => {
                return Err(format!(
                    "error: unknown argument {} (only --dry-run)",
                    other
                ));
            }
        }
    }
    Ok(dry_run)
}

/// The top-level `"version"` string in `<tool_dir>/vitruvian-tool.json`.
pub fn read_manifest_version(tool_dir: &Path) -> Result<String, String> {
    let manifest_path = tool_dir.join("vitruvian-tool.json");
    let content = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("error: cannot read {}: {}", manifest_path.display(), e))?;
    let parsed = json::loads(&content).map_err(|e| {
        format!(
            "error: invalid JSON in {}: {}",
            manifest_path.display(),
            e.python_str()
        )
    })?;
    parsed
        .get("version")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("error: no \"version\" in {}", manifest_path.display()))
}

/// Refuses a release whose version is not the one `vitruvian-tool.json` says.
pub fn check_manifest_version(tool_dir: &Path, version: &str) -> Result<(), String> {
    let manifest_version = read_manifest_version(tool_dir)?;
    if manifest_version != version {
        return Err(format!(
            "error: vitruvian-tool.json says {}, the release is {}",
            manifest_version, version
        ));
    }
    Ok(())
}

fn bazel_build(ext: &Extension, root: &Path) -> Result<(), String> {
    let key = std::env::var("BUILDBUDDY_API_KEY").ok();
    let status = Command::new("bazel")
        .args(ext.build_args(key.as_deref()))
        .current_dir(root)
        .status()
        .map_err(|e| format!("error: failed to run bazel: {}", e))?;
    if !status.success() {
        return Err("error: bazel build failed".to_string());
    }
    Ok(())
}

fn stage_folder(ext: &Extension, root: &Path, version: &str) -> Result<(PathBuf, PathBuf), String> {
    let built_dir = ext.built_dir(root);
    let manifest = built_dir.join("vitruvian-tool.json");
    if !manifest.exists() {
        return Err(format!(
            "error: bazel left no built/{}/vitruvian-tool.json",
            ext.folder
        ));
    }

    let work_base = std::env::var("RUNNER_TEMP")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let work = work_base.join(format!("{}-dist", ext.folder));
    if work.exists() {
        fs::remove_dir_all(&work)
            .map_err(|e| format!("error: cannot clean {}: {}", work.display(), e))?;
    }
    let stage = work.join("stage");
    let dist = work.join("dist");
    fs::create_dir_all(&stage)
        .map_err(|e| format!("error: cannot create {}: {}", stage.display(), e))?;
    fs::create_dir_all(&dist)
        .map_err(|e| format!("error: cannot create {}: {}", dist.display(), e))?;

    copy_dir_all(&built_dir, &stage)?;

    let tool_bin = stage.join("bin/tool");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tool_bin, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("error: chmod bin/tool: {}", e))?;
    }

    check_macho(&tool_bin)?;

    let asset = ext.asset_name(version);
    let asset_path = dist.join(&asset);
    let status = Command::new("zip")
        .args(["-q", "-r", "-X"])
        .arg(&asset_path)
        .arg(".")
        .current_dir(&stage)
        .status()
        .map_err(|e| format!("error: zip: {}", e))?;
    if !status.success() {
        return Err("error: zip failed".to_string());
    }

    write_sha256(&dist, &asset)?;

    Ok((dist, asset_path))
}

/// Copies every file and folder under `src` into `dst` (which must exist).
pub fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    for entry in
        fs::read_dir(src).map_err(|e| format!("error: read_dir {}: {}", src.display(), e))?
    {
        let entry = entry.map_err(|e| format!("error: dir entry: {}", e))?;
        let ty = entry
            .file_type()
            .map_err(|e| format!("error: file_type: {}", e))?;
        let dest = dst.join(entry.file_name());
        if ty.is_dir() {
            fs::create_dir_all(&dest)
                .map_err(|e| format!("error: mkdir {}: {}", dest.display(), e))?;
            copy_dir_all(&entry.path(), &dest)?;
        } else {
            fs::copy(entry.path(), &dest)
                .map_err(|e| format!("error: copy to {}: {}", dest.display(), e))?;
        }
    }
    Ok(())
}

/// Accepts a `file -b` description only when it names a Mach-O program.
pub fn macho_description_ok(desc: &str) -> Result<(), String> {
    if !desc.contains("Mach-O") {
        return Err(format!(
            "error: bin/tool is not a Mac program ({}); package it on macOS",
            desc.trim()
        ));
    }
    Ok(())
}

fn check_macho(tool_bin: &Path) -> Result<(), String> {
    let output = Command::new("file")
        .arg("-b")
        .arg(tool_bin)
        .output()
        .map_err(|e| format!("error: file -b: {}", e))?;
    macho_description_ok(&String::from_utf8_lossy(&output.stdout))
}

fn write_sha256(dist: &Path, asset: &str) -> Result<(), String> {
    let sha_file = dist.join(format!("{}.sha256", asset));
    let result = Command::new("sha256sum")
        .arg(asset)
        .current_dir(dist)
        .output();
    let output = match result {
        Ok(o) if o.status.success() => o,
        _ => Command::new("shasum")
            .args(["-a", "256", asset])
            .current_dir(dist)
            .output()
            .map_err(|e| format!("error: shasum: {}", e))?,
    };
    if !output.status.success() {
        return Err("error: sha256 computation failed".to_string());
    }
    fs::write(&sha_file, &output.stdout)
        .map_err(|e| format!("error: write {}: {}", sha_file.display(), e))?;
    print!("{}", String::from_utf8_lossy(&output.stdout));
    Ok(())
}

fn print_size(asset_path: &Path) -> Result<(), String> {
    let meta = fs::metadata(asset_path)
        .map_err(|e| format!("error: stat {}: {}", asset_path.display(), e))?;
    eprintln!("==> {} (size: {})", asset_path.display(), meta.len());
    Ok(())
}

fn upload(tag: &str, dist: &Path, asset: &str) -> Result<(), String> {
    let repo = std::env::var("GITHUB_REPOSITORY")
        .unwrap_or_else(|_| "VitruvianSoftware/vitruvian-core".to_string());
    let asset_path = dist.join(asset);
    let sha_path = dist.join(format!("{}.sha256", asset));
    eprintln!(
        "==> Attaching {} to GitHub Release {} in {}",
        asset, tag, repo
    );
    let status = Command::new("gh")
        .args(["release", "upload", tag])
        .arg(&asset_path)
        .arg(&sha_path)
        .args(["--repo", &repo, "--clobber"])
        .status()
        .map_err(|e| format!("error: gh release upload: {}", e))?;
    if !status.success() {
        return Err("error: gh release upload failed".to_string());
    }
    eprintln!("==> Upload completed.");
    Ok(())
}

/// The progress line printed before the build.
pub fn packaging_line(ext: &Extension, version: &str, tag: &str) -> String {
    format!(
        "==> Packaging {} extension v{}{}",
        ext.display_name,
        version,
        if tag.is_empty() {
            String::new()
        } else {
            format!(" (tag: {})", tag)
        }
    )
}

/// The whole `:publish-tool` program. Returns the exit code: 2 for a bad
/// flag, 1 for any failure, 0 otherwise.
///
/// Reads `TOOL_DIR`, `ROOT`, `BUILD_WORKSPACE_DIRECTORY`, `TAG`, `VERSION`,
/// `BUILDBUDDY_API_KEY`, `RUNNER_TEMP` and `GITHUB_REPOSITORY`.
pub fn run(ext: &Extension, args: &[String]) -> i32 {
    let dry_run = match parse_args(args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return 2;
        }
    };

    let script_dir = match std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
    {
        Some(d) => d,
        None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    };

    let tool_dir = std::env::var("TOOL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            if let Ok(bwd) = std::env::var("BUILD_WORKSPACE_DIRECTORY") {
                return PathBuf::from(bwd).join(ext.package);
            }
            script_dir
                .ancestors()
                .find(|p| p.join("vitruvian-tool.json").exists())
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."))
        });
    let root = std::env::var("ROOT")
        .or_else(|_| std::env::var("BUILD_WORKSPACE_DIRECTORY"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| ext.root_from_tool_dir(&tool_dir));

    let tag = std::env::var("TAG").unwrap_or_default();
    let env_version = std::env::var("VERSION").unwrap_or_default();
    let version = match ext.resolve_version(&tag, &env_version, &tool_dir) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };

    if let Err(e) = check_manifest_version(&tool_dir, &version) {
        eprintln!("{}", e);
        return 1;
    }

    eprintln!("{}", packaging_line(ext, &version, &tag));

    if let Err(e) = bazel_build(ext, &root) {
        eprintln!("{}", e);
        return 1;
    }

    let (dist, asset_path) = match stage_folder(ext, &root, &version) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };

    if let Err(e) = print_size(&asset_path) {
        eprintln!("{}", e);
        return 1;
    }

    if dry_run {
        eprintln!(
            "==> Dry run: the extension's zip is in {}; nothing uploaded.",
            dist.display()
        );
        return 0;
    }
    if tag.is_empty() {
        eprintln!(
            "==> No TAG: the extension's zip is in {}; nothing uploaded.",
            dist.display()
        );
        return 0;
    }

    if let Err(e) = upload(&tag, &dist, &ext.asset_name(&version)) {
        eprintln!("{}", e);
        return 1;
    }

    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::scratch_dir;

    const HUB: Extension = Extension {
        package: "apps/extensions/atrium/vitruvian-hub",
        tag_prefix: "vitruvian-hub-v",
        folder: "vitruvian-hub",
        asset_prefix: "VitruvianHub",
        display_name: "Vitruvian Hub",
        build_flags: &["--config=macos-app"],
    };

    const NO_FLAGS: Extension = Extension {
        package: "apps/mcp/vitruvian-pagerduty-mcp/atrium-extension",
        tag_prefix: "vitruvian-pagerduty-mcp-v",
        folder: "vitruvian-pagerduty",
        asset_prefix: "VitruvianPagerDuty",
        display_name: "Vitruvian PagerDuty",
        build_flags: &[],
    };

    fn manifest_dir(name: &str, body: &str) -> PathBuf {
        let dir = scratch_dir(name);
        fs::write(dir.join("vitruvian-tool.json"), body).unwrap();
        dir
    }

    #[test]
    fn derive_version_strips_the_prefix() {
        assert_eq!(HUB.derive_version("vitruvian-hub-v1.2.3"), "1.2.3");
    }

    #[test]
    fn derive_version_without_prefix_keeps_the_tag() {
        assert_eq!(HUB.derive_version("1.0.0"), "1.0.0");
    }

    #[test]
    fn derive_version_partial_prefix_keeps_the_tag() {
        assert_eq!(HUB.derive_version("v1.0.0"), "v1.0.0");
        assert_eq!(
            HUB.derive_version("vitruvian-tv-v1.0.0"),
            "vitruvian-tv-v1.0.0"
        );
    }

    #[test]
    fn parse_args_dry_run() {
        let args = vec!["publish-tool".into(), "--dry-run".into()];
        assert!(parse_args(&args).unwrap());
    }

    #[test]
    fn parse_args_no_flags() {
        let args = vec!["publish-tool".into()];
        assert!(!parse_args(&args).unwrap());
    }

    #[test]
    fn parse_args_unknown() {
        let args = vec!["publish-tool".into(), "--foo".into()];
        let err = parse_args(&args).unwrap_err();
        assert_eq!(err, "error: unknown argument --foo (only --dry-run)");
    }

    #[test]
    fn parse_args_unknown_after_dry_run() {
        let args = vec!["publish-tool".into(), "--dry-run".into(), "x".into()];
        assert!(parse_args(&args)
            .unwrap_err()
            .contains("unknown argument x"));
    }

    #[test]
    fn read_manifest_version_valid() {
        let dir = manifest_dir(
            "read_valid",
            r#"{"id":"dev.vitruvian.tv","version":"2.1.0"}"#,
        );
        assert_eq!(read_manifest_version(&dir).unwrap(), "2.1.0");
    }

    #[test]
    fn read_manifest_version_missing_file() {
        let dir = scratch_dir("read_missing");
        let err = read_manifest_version(&dir).unwrap_err();
        assert!(err.starts_with("error: cannot read "), "{err}");
    }

    #[test]
    fn read_manifest_version_no_version_key() {
        let dir = manifest_dir("read_nokey", r#"{"id":"dev.vitruvian.tv"}"#);
        let err = read_manifest_version(&dir).unwrap_err();
        assert!(err.starts_with("error: no \"version\" in "), "{err}");
    }

    #[test]
    fn read_manifest_version_non_string_version() {
        let dir = manifest_dir("read_number", r#"{"version":1}"#);
        assert!(read_manifest_version(&dir).is_err());
    }

    #[test]
    fn read_manifest_version_nested_version_is_not_top_level() {
        let dir = manifest_dir("read_nested", r#"{"tool":{"version":"1.0.0"}}"#);
        assert!(read_manifest_version(&dir).is_err());
    }

    #[test]
    fn read_manifest_version_invalid_json() {
        let dir = manifest_dir("read_invalid", r#"{"version": "1.0.0""#);
        let err = read_manifest_version(&dir).unwrap_err();
        assert!(err.starts_with("error: invalid JSON in "), "{err}");
    }

    #[test]
    fn read_manifest_version_top_level_array() {
        let dir = manifest_dir("read_array", r#"["version"]"#);
        assert!(read_manifest_version(&dir).is_err());
    }

    #[test]
    fn check_manifest_version_match() {
        let dir = manifest_dir("check_match", r#"{"version":"1.0.0"}"#);
        assert!(check_manifest_version(&dir, "1.0.0").is_ok());
    }

    #[test]
    fn check_manifest_version_mismatch() {
        let dir = manifest_dir("check_mismatch", r#"{"version":"1.0.0"}"#);
        let err = check_manifest_version(&dir, "2.0.0").unwrap_err();
        assert_eq!(
            err,
            "error: vitruvian-tool.json says 1.0.0, the release is 2.0.0"
        );
    }

    #[test]
    fn resolve_version_priority() {
        let dir = manifest_dir("resolve", r#"{"version":"0.1.0"}"#);
        assert_eq!(
            HUB.resolve_version("vitruvian-hub-v1.0.0", "2.0.0", &dir)
                .unwrap(),
            "2.0.0"
        );
        assert_eq!(
            HUB.resolve_version("vitruvian-hub-v1.2.3", "", &dir)
                .unwrap(),
            "1.2.3"
        );
        assert_eq!(HUB.resolve_version("", "", &dir).unwrap(), "0.1.0");
    }

    #[test]
    fn resolve_version_without_manifest_fails_only_when_needed() {
        let dir = scratch_dir("resolve_missing");
        assert_eq!(HUB.resolve_version("", "3.0.0", &dir).unwrap(), "3.0.0");
        assert!(HUB.resolve_version("", "", &dir).is_err());
    }

    #[test]
    fn asset_name_and_built_dir() {
        assert_eq!(HUB.asset_name("1.2.3"), "VitruvianHub-1.2.3-tool.zip");
        assert_eq!(
            HUB.built_dir(Path::new("/r")),
            PathBuf::from("/r/bazel-bin/apps/extensions/atrium/vitruvian-hub/built/vitruvian-hub")
        );
    }

    #[test]
    fn build_args_with_and_without_flags_and_cache() {
        assert_eq!(
            HUB.build_args(None),
            [
                "build",
                "--config=macos-app",
                "//apps/extensions/atrium/vitruvian-hub:tool-folder"
            ]
        );
        assert_eq!(
            NO_FLAGS.build_args(Some("k")),
            [
                "build",
                "--config=remotecache-ci",
                "--remote_header=x-buildbuddy-api-key=k",
                "//apps/mcp/vitruvian-pagerduty-mcp/atrium-extension:tool-folder"
            ]
        );
    }

    #[test]
    fn root_from_tool_dir_climbs_one_level_per_package_component() {
        assert_eq!(
            HUB.root_from_tool_dir(Path::new("/w/apps/extensions/atrium/vitruvian-hub")),
            PathBuf::from("/w")
        );
        assert_eq!(
            NO_FLAGS.root_from_tool_dir(Path::new(
                "/w/apps/mcp/vitruvian-pagerduty-mcp/atrium-extension"
            )),
            PathBuf::from("/w")
        );
        assert_eq!(
            HUB.root_from_tool_dir(Path::new("vitruvian-hub")),
            PathBuf::from(".")
        );
    }

    #[test]
    fn packaging_line_with_and_without_tag() {
        assert_eq!(
            packaging_line(&HUB, "1.0.0", ""),
            "==> Packaging Vitruvian Hub extension v1.0.0"
        );
        assert_eq!(
            packaging_line(&HUB, "1.0.0", "vitruvian-hub-v1.0.0"),
            "==> Packaging Vitruvian Hub extension v1.0.0 (tag: vitruvian-hub-v1.0.0)"
        );
    }

    #[test]
    fn macho_description_check() {
        assert!(macho_description_ok("Mach-O 64-bit executable arm64").is_ok());
        let err = macho_description_ok("ELF 64-bit LSB executable\n").unwrap_err();
        assert_eq!(
            err,
            "error: bin/tool is not a Mac program (ELF 64-bit LSB executable); package it on macOS"
        );
    }

    #[test]
    fn copy_dir_all_copies_nested_files() {
        let src = scratch_dir("copy_src");
        fs::create_dir_all(src.join("bin")).unwrap();
        fs::write(src.join("vitruvian-tool.json"), "{}").unwrap();
        fs::write(src.join("bin/tool"), "x").unwrap();
        let dst = scratch_dir("copy_dst");
        copy_dir_all(&src, &dst).unwrap();
        assert_eq!(fs::read_to_string(dst.join("bin/tool")).unwrap(), "x");
        assert_eq!(
            fs::read_to_string(dst.join("vitruvian-tool.json")).unwrap(),
            "{}"
        );
    }

    #[test]
    fn run_rejects_unknown_flags_with_exit_code_2() {
        let args = vec!["publish-tool".into(), "--upload".into()];
        assert_eq!(run(&HUB, &args), 2);
    }
}
