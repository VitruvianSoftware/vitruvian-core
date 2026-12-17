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

//! bump.py: updates one tool's catalog entry from one of its releases, and
//! the helpers the catalog workflows run (`plan`, `await`, `foreign`, `older`,
//! `arm`, `automerge`). Exit status: 0 done or nothing to do, 1 refused,
//! 10 not ready, 11 not listed, 12 GitHub did not hand over a file.

use std::path::{Path, PathBuf};

use crate::argparse::{Kind, Opt, Parser};
use crate::crypto::sha256;
use crate::here::TempDir;
use crate::json::{self, Dict, DictExt, Value, ValueExt};
use crate::pyerr::{self, Crash, Res};
use crate::pyre::{self, Regex};
use crate::rules::{self, SemVer};
use crate::zip::{ZipFile, ZipInfo};
use crate::{catalogue, macho, plist, py, pypath, schema, timefmt};

pub const OK: i32 = 0;
pub const REFUSED: i32 = 1;
pub const NOT_READY: i32 = 10;
pub const NOT_LISTED: i32 = 11;
pub const UNAVAILABLE: i32 = 12;

pub const CATALOG: &str = "catalog/tools.json";
pub const SCHEMA: &str = "catalog/catalog.schema.json";
pub const SOURCES: &str = "catalog/sources.json";
pub const APP_INFO: &str = "apps/desktop/vitruvian-atrium/Resources/Info.plist";
pub const HOME_REPO: &str = "VitruvianSoftware/vitruvian-core";
pub const AUTOMERGE_MARK: &str = "<!-- catalog-bump: may merge itself -->";
pub const FOREIGN_MARK: &str = "<!-- catalog-bump: foreign commits -->";
pub const HELD_MARK: &str = "<!-- catalog-bump: held for a person -->";
pub const TRAILER: &str = "Catalog-Bump";
pub const HOLDS: [&str; 2] = ["needs-human", "do-not-automerge"];
pub const ARCHES: [&str; 2] = ["arm64", "x86_64"];
pub const BUMP_FILES: [&str; 2] = [CATALOG, "apps/web/vitruviansoftware-dev/_data/tools.yml"];
pub const APP_AUTHORS: [&str; 2] = [
    "app/vitruvian-copybara-sync",
    "vitruvian-copybara-sync[bot]",
];
pub const MERGEABLE_TRIES: usize = 6;
pub const MERGEABLE_WAIT: u64 = 5;
pub const DEFAULT_AWAIT_TIMEOUT: u64 = 3600;
pub const DEFAULT_AWAIT_INTERVAL: u64 = 60;

fn branch_re() -> Regex {
    pyre::fixed(r"^catalog/bump-(?P<id>[a-z0-9.-]+)-(?P<version>[0-9]+\.[0-9]+\.[0-9]+)$")
}

/// Why bump stopped short of a bump.
#[derive(Debug)]
pub enum Stop {
    Refused(Vec<String>),
    NotReady(String),
    Unavailable(String),
    NotListed(String),
    Crash(Crash),
}

impl From<Crash> for Stop {
    fn from(c: Crash) -> Stop {
        Stop::Crash(c)
    }
}

type BRes<T> = Result<T, Stop>;

fn refused(reason: impl Into<String>) -> Stop {
    Stop::Refused(vec![reason.into()])
}

/// `notice(message)`.
pub fn notice(message: &str) {
    let prefix = match std::env::var_os("GITHUB_ACTIONS") {
        Some(v) if !v.is_empty() => "::notice::",
        _ => "",
    };
    println!("{}{}", prefix, message);
}

// --- The table of sources -----------------------------------------------------

/// `load_sources(path)`.
pub fn load_sources(path: &str) -> Res<Value> {
    let data = json::loads(&pyerr::read_text(path)?)?;
    let rows = py::get_or(&data, "sources", Value::Arr(vec![]))?;
    for row in rows.py_iter()? {
        for key in ["id", "repo", "tagPrefix", "asset", "uploader"] {
            let v = row.get_v(key)?;
            if !matches!(&v, Value::Str(s) if !s.is_empty()) {
                return Err(Crash::system_exit(format!(
                    "sources.json: a row has no {}: {}",
                    key,
                    row.repr()
                )));
            }
        }
        if !row
            .at("asset")?
            .as_str()
            .unwrap_or("")
            .contains("{version}")
        {
            return Err(Crash::system_exit(format!(
                "sources.json: {}'s asset has no {{version}}",
                row.at("id")?.py_str()
            )));
        }
        if !matches!(row.get_or("universal", Value::Bool(false))?, Value::Bool(_)) {
            return Err(Crash::system_exit(format!(
                "sources.json: {}'s universal is not true or false",
                row.at("id")?.py_str()
            )));
        }
        let workflow = row.get_v("releaseWorkflow")?;
        if !workflow.is_null() && !matches!(&workflow, Value::Str(s) if !s.is_empty()) {
            return Err(Crash::system_exit(format!(
                "sources.json: {}'s releaseWorkflow is not a workflow name",
                row.at("id")?.py_str()
            )));
        }
        let manifest = row.get_v("releaseManifest")?;
        if !manifest.is_null() && !matches!(&manifest, Value::Str(s) if !s.is_empty()) {
            return Err(Crash::system_exit(format!(
                "sources.json: {}'s releaseManifest is not a file path",
                row.at("id")?.py_str()
            )));
        }
        let arches = row.get_v("architectures")?;
        if !arches.is_null() {
            let entries = match &arches {
                Value::Obj(entries) if !entries.is_empty() => entries,
                _ => {
                    return Err(Crash::system_exit(format!(
                        "sources.json: {}'s architectures is not a non-empty object",
                        row.at("id")?.py_str()
                    )));
                }
            };
            for (arch, pattern) in entries {
                if !ARCHES.contains(&arch.as_str()) {
                    return Err(Crash::system_exit(format!(
                        "sources.json: {}'s architectures has unknown key {}",
                        row.at("id")?.py_str(),
                        arch
                    )));
                }
                if !matches!(pattern, Value::Str(s) if s.contains("{version}")) {
                    return Err(Crash::system_exit(format!(
                        "sources.json: {}'s architectures.{} has no {{version}}",
                        row.at("id")?.py_str(),
                        arch
                    )));
                }
            }
        }
    }
    Ok(data)
}

/// A row's string field (load_sources checked it is one).
fn f(row: &Value, key: &str) -> String {
    row.field(key).map(|v| v.py_str()).unwrap_or_default()
}

/// `row_for(sources, tool_id)`.
pub fn row_for(sources: &Value, tool_id: &str) -> BRes<Value> {
    for row in sources.at("sources")?.py_iter()? {
        if json::py_eq(row.at("id")?, &json::s(tool_id)) {
            return Ok(row);
        }
    }
    Err(refused(format!(
        "{} has no row in catalog/sources.json, so no release updates it",
        tool_id
    )))
}

/// `version_of(row, tag)`.
pub fn version_of(row: &Value, tag: &str) -> Option<String> {
    let prefix = f(row, "tagPrefix");
    let version = tag.strip_prefix(prefix.as_str())?;
    rules::semver_str(version).map(|_| version.to_string())
}

fn semver_of(text: &str) -> Option<SemVer> {
    rules::semver_str(text)
}

pub fn asset_name(row: &Value, version: &str) -> String {
    f(row, "asset").replace("{version}", version)
}

pub fn arch_asset_name(pattern: &str, version: &str) -> String {
    pattern.replace("{version}", version)
}

pub fn asset_download_url(row: &Value, tag: &str, name: &str) -> String {
    format!(
        "https://github.com/{}/releases/download/{}/{}",
        f(row, "repo"),
        tag,
        name
    )
}

pub fn download_url(row: &Value, tag: &str, version: &str) -> String {
    asset_download_url(row, tag, &asset_name(row, version))
}

pub fn branch_for(tool_id: &str, version: &str) -> String {
    format!("catalog/bump-{}-{}", tool_id, version)
}

// --- Where a release is read from ---------------------------------------------

/// `gh(args)`: its output, or None (having passed its stderr on) when it
/// fails.
pub fn gh(args: &[String]) -> Res<Option<Vec<u8>>> {
    let done = std::process::Command::new("gh")
        .args(args)
        .stdin(std::process::Stdio::inherit())
        .output()
        .map_err(|e| Crash::os(&e, Some("gh")))?;
    if !done.status.success() {
        eprint!("{}", String::from_utf8_lossy(&done.stderr));
        return Ok(None);
    }
    Ok(Some(done.stdout))
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).collect()
}

/// Where a release's metadata and files come from.
pub trait Release {
    fn metadata(&self) -> Res<Option<Value>>;
    fn fetch(&self, asset: &Value) -> Res<Option<Vec<u8>>>;
}

pub struct GhRelease {
    pub repo: String,
    pub tag: String,
}

impl Release for GhRelease {
    fn metadata(&self) -> Res<Option<Value>> {
        gh_release(&self.repo, &self.tag)
    }

    fn fetch(&self, asset: &Value) -> Res<Option<Vec<u8>>> {
        gh(&strings(&[
            "api",
            "-H",
            "Accept: application/octet-stream",
            &format!(
                "repos/{}/releases/assets/{}",
                self.repo,
                asset.at("id")?.py_str()
            ),
        ]))
    }
}

pub struct FolderRelease {
    pub folder: String,
}

impl Release for FolderRelease {
    fn metadata(&self) -> Res<Option<Value>> {
        let path = pypath::join(&self.folder, "release.json");
        if !Path::new(&path).exists() {
            return Ok(None);
        }
        Ok(Some(json::loads(&pyerr::read_text(&path)?)?))
    }

    fn fetch(&self, asset: &Value) -> Res<Option<Vec<u8>>> {
        let name = match asset.at("name")? {
            Value::Str(s) => s.clone(),
            other => {
                return Err(Crash::new(
                    "TypeError",
                    format!(
                        "unsupported operand type(s) for /: 'PosixPath' and '{}'",
                        other.type_name()
                    ),
                ))
            }
        };
        let path = pypath::join(&self.folder, &name);
        if !Path::new(&path).exists() {
            return Ok(None);
        }
        Ok(Some(pyerr::read_bytes(&path)?))
    }
}

// --- Mach-O: which Macs a program runs on --------------------------------------

/// The oldest macOS the app runs on: a copy of `LSMinimumSystemVersion` in
/// [`APP_INFO`], which `catalog_test` holds equal to that file.
///
/// It is here for each extension's `:minos_test`. A test that read the
/// app's Info.plist would depend on the app's package, and the presubmit
/// planner wakes a Mac unit for any change in a package its targets reach
/// (`tools/pipeline/replay/README.md`). A release is still checked against
/// the file itself, by [`app_oldest_macos`].
pub const APP_OLDEST_MACOS: macho::Version = (14, 0, 0);

/// `app_oldest_macos(root)`.
pub fn app_oldest_macos(root: &str) -> Res<macho::Version> {
    let path = pypath::join(root, APP_INFO);
    let data = pyerr::read_bytes(&path)?;
    let info = plist::load(&data).map_err(|m| Crash::from_text(&m))?;
    let text = info.get_or("LSMinimumSystemVersion", json::s(""))?;
    let text = py::want_str(&text, "split")?.to_string();
    let parts: Vec<&str> = text.split('.').collect();
    let digits = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
    if !(1..=3).contains(&parts.len()) || !parts.iter().all(|p| digits(p)) {
        return Err(Crash::system_exit(format!(
            "{}: LSMinimumSystemVersion is {}",
            APP_INFO,
            crate::pystr::repr_str(&text)
        )));
    }
    let mut n = [0u32; 3];
    for (i, p) in parts.iter().enumerate() {
        n[i] = p.parse().unwrap_or(u32::MAX);
    }
    Ok((n[0], n[1], n[2]))
}

/// `binary_problems(row, archive, manifest, oldest)`.
pub fn binary_problems(
    row: &Value,
    archive: &ZipFile,
    manifest: &Value,
    oldest: macho::Version,
) -> Res<Vec<String>> {
    binary_problems_for(row, archive, manifest, oldest, None)
}

fn binary_problems_for(
    row: &Value,
    archive: &ZipFile,
    manifest: &Value,
    oldest: macho::Version,
    required_arch: Option<&str>,
) -> Res<Vec<String>> {
    let mut found = Vec::new();
    let mut programs: Vec<(String, Vec<macho::Slice>)> = Vec::new();
    for info in archive.infolist() {
        if info.is_dir() {
            continue;
        }
        let data = read_entry(archive, info)?;
        match macho::macho_slices(&data) {
            Err(error) => {
                found.push(format!(
                    "{} is a Mach-O that cannot be read: {}",
                    info.filename, error
                ));
                continue;
            }
            Ok(Some(slices)) if !slices.is_empty() => {
                match programs.iter_mut().find(|(n, _)| *n == info.filename) {
                    Some(slot) => slot.1 = slices,
                    None => programs.push((info.filename.clone(), slices)),
                }
            }
            Ok(_) => {}
        }
    }
    programs.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, slices) in &programs {
        for (arch, needs) in slices {
            match needs {
                None => found.push(format!("{} ({}) names no oldest macOS", name, arch)),
                Some(v) if *v > oldest => found.push(format!(
                    "{} ({}) needs macOS {}; the app runs on macOS {}, where it would install and fail",
                    name,
                    arch,
                    macho::version_text(*v),
                    macho::version_text(oldest)
                )),
                _ => {}
            }
        }
    }
    let check_exec = |found: &mut Vec<String>, msg_suffix: &str| -> Res<()> {
        let runtime = manifest.get_or("runtime", Value::Obj(Dict::new()))?;
        let program = runtime.get_or("exec", json::s(""))?;
        json::key(&program)?;
        let listed = match &program {
            Value::Str(p) => programs.iter().any(|(n, _)| n == p),
            _ => false,
        };
        if !listed {
            let shown = if program.truthy() {
                program.py_str()
            } else {
                "its program".into()
            };
            found.push(format!("{} {}", shown, msg_suffix));
        }
        Ok(())
    };
    if let Some(arch) = required_arch {
        check_exec(
            &mut found,
            &format!(
                "is not a Mach-O containing {}, as {}'s {} download needs",
                arch,
                f(row, "id"),
                arch
            ),
        )?;
        for (name, slices) in &programs {
            let mut archs: Vec<String> = slices.iter().map(|(a, _)| a.clone()).collect();
            archs.sort();
            archs.dedup();
            if !archs.iter().any(|a| a == arch) {
                found.push(format!(
                    "{} is {}, missing {} (needed for downloads.{})",
                    name,
                    archs.join(", "),
                    arch,
                    arch
                ));
            }
        }
    } else if row.get_v("universal")?.truthy() {
        check_exec(
            &mut found,
            &format!(
                "is not a Mach-O, not universal (x86_64 and arm64), as {}'s has been",
                f(row, "id")
            ),
        )?;
        for (name, slices) in &programs {
            let mut archs: Vec<String> = slices.iter().map(|(a, _)| a.clone()).collect();
            archs.sort();
            archs.dedup();
            if !(archs.iter().any(|a| a == "x86_64") && archs.iter().any(|a| a == "arm64")) {
                found.push(format!(
                    "{} is {}, not universal (x86_64 and arm64), as {}'s programs have been",
                    name,
                    archs.join(", "),
                    f(row, "id")
                ));
            }
        }
    }
    Ok(found)
}

fn read_entry(archive: &ZipFile, info: &ZipInfo) -> Res<Vec<u8>> {
    archive.read(info).map_err(|m| Crash::from_text(&m))
}

// --- The checks ---------------------------------------------------------------

fn sidecar_re() -> Regex {
    pyre::fixed(r"^([0-9a-f]{64})\s+\*?(\S.*?)\s*$")
}

fn assets_by_name(meta: &Value) -> Res<Vec<(json::Key, Value)>> {
    let mut assets: Vec<(json::Key, Value)> = Vec::new();
    for a in meta.get_or("assets", Value::Arr(vec![]))?.py_iter()? {
        let k = json::key(&a.get_v("name")?)?;
        match assets.iter_mut().find(|(ek, _)| *ek == k) {
            Some(slot) => slot.1 = a,
            None => assets.push((k, a)),
        }
    }
    Ok(assets)
}

#[allow(clippy::too_many_arguments)]
fn check_asset_zip(
    row: &Value,
    tag: &str,
    version: &str,
    name: &str,
    asset: &Value,
    sidecar: Option<Value>,
    release: &dyn Release,
    work: &Path,
    oldest: macho::Version,
    required_arch: Option<&str>,
) -> BRes<(String, usize, Value)> {
    let mut reasons = Vec::new();
    if sidecar.is_none() {
        reasons.push(format!(
            "{} has {} but no {}.sha256 to check it against",
            tag, name, name
        ));
    }
    let uploader = row.at("uploader")?.clone();
    for each in [Some(asset), sidecar.as_ref()].into_iter().flatten() {
        let up = each.get_v("uploader")?;
        let up = if up.truthy() {
            up
        } else {
            Value::Obj(Dict::new())
        };
        let who = up.get_v("login")?;
        if !json::py_eq(&who, &uploader) {
            let shown = if who.truthy() {
                who.py_str()
            } else {
                "nobody GitHub names".into()
            };
            reasons.push(format!(
                "{} was uploaded by {}, not {}, who uploads {}'s releases",
                each.at("name")?.py_str(),
                shown,
                uploader.py_str(),
                f(row, "id")
            ));
        }
    }
    let digest = asset.get_v("digest")?;
    let digest = if digest.truthy() { digest } else { json::s("") };
    let digest = py::want_str(&digest, "startswith")?.to_string();
    if !digest.starts_with("sha256:") {
        let shown = if digest.is_empty() {
            "none".to_string()
        } else {
            digest.clone()
        };
        reasons.push(format!(
            "GitHub records no SHA-256 for {} ({})",
            name, shown
        ));
    }
    if !reasons.is_empty() {
        return Err(Stop::Refused(reasons));
    }
    let sidecar = sidecar.unwrap();
    let data = release.fetch(asset)?;
    let side = release.fetch(&sidecar)?;
    let data =
        data.ok_or_else(|| Stop::Unavailable(format!("{} could not be downloaded", name)))?;
    let side =
        side.ok_or_else(|| Stop::Unavailable(format!("{}.sha256 could not be downloaded", name)))?;
    let sha = sha256::hexdigest(&data);
    let size = asset.get_v("size")?;
    if !json::py_eq(&json::int(data.len() as i128), &size) {
        reasons.push(format!(
            "{} is {} bytes, GitHub says {}",
            name,
            data.len(),
            size.py_str()
        ));
    }
    if sha != digest["sha256:".len()..] {
        reasons.push(format!(
            "{}'s SHA-256 is {}, GitHub says {}",
            name, sha, digest
        ));
    }
    let first_line = String::from_utf8_lossy(&side)
        .split('\n')
        .next()
        .unwrap_or("")
        .to_string();
    match sidecar_re().match_(&first_line) {
        None => reasons.push(format!("{}.sha256 is not `<sha256>  <file name>`", name)),
        Some(m) => {
            let said = m.group(1).unwrap_or_default();
            let file = m.group(2).unwrap_or_default();
            if said != sha {
                reasons.push(format!(
                    "{}.sha256 says {}, the zip's is {}",
                    name, said, sha
                ));
            }
            if pypath::basename(&file) != name {
                reasons.push(format!("{}.sha256 is the checksum of {}", name, file));
            }
        }
    }
    if !reasons.is_empty() {
        return Err(Stop::Refused(reasons));
    }

    let path = work.join(name);
    std::fs::write(&path, &data).map_err(|e| pyerr::os_stop(&e, &path))?;
    let problems = rules::zip_problems(&path)?;
    if !problems.is_empty() {
        return Err(Stop::Refused(
            problems
                .into_iter()
                .map(|p| format!("{}: {}", name, p))
                .collect(),
        ));
    }
    let archive = rules::open_zip(&path)?
        .ok_or_else(|| Crash::new("zipfile.BadZipFile", "File is not a zip file"))?;
    let info = archive
        .getinfo("vitruvian-tool.json")
        .ok_or_else(|| Crash::key_error("vitruvian-tool.json"))?
        .clone();
    let raw = read_entry(&archive, &info)?;
    let manifest = match json::loads_bytes(&raw) {
        Ok(m) => m,
        Err(e) if e.is_value_error() => {
            return Err(refused(format!(
                "{}'s vitruvian-tool.json cannot be read: {}",
                name, e.msg
            )))
        }
        Err(e) => return Err(e.into()),
    };
    let id = manifest.get_v("id")?;
    if !json::py_eq(&id, row.at("id")?) {
        reasons.push(format!(
            "the manifest's id is {}, not {}",
            id.py_str(),
            f(row, "id")
        ));
    }
    let mv = manifest.get_v("version")?;
    if !json::py_eq(&mv, &json::s(version)) {
        reasons.push(format!(
            "the manifest's version is {}, the tag's is {}",
            mv.py_str(),
            version
        ));
    }
    reasons.extend(binary_problems_for(
        row,
        &archive,
        &manifest,
        oldest,
        required_arch,
    )?);
    if !reasons.is_empty() {
        return Err(Stop::Refused(reasons));
    }
    Ok((sha, data.len(), manifest))
}

/// `checked_zip(row, tag, version, release, work, oldest)`: the release's
/// metadata, the zip's SHA-256, its size and its manifest.
pub fn checked_zip(
    row: &Value,
    tag: &str,
    version: &str,
    release: &dyn Release,
    work: &Path,
    oldest: macho::Version,
) -> BRes<(Value, String, usize, Value)> {
    let meta = match release.metadata()? {
        None => {
            return Err(Stop::NotReady(format!(
                "{} has no release tagged {}",
                f(row, "repo"),
                tag
            )))
        }
        Some(m) => m,
    };
    if meta.get_v("draft")?.truthy() || meta.get_v("prerelease")?.truthy() {
        return Err(Stop::NotReady(format!(
            "{} is a draft or a pre-release",
            tag
        )));
    }
    let assets = assets_by_name(&meta)?;
    let lookup = |n: &str| {
        assets
            .iter()
            .find(|(k, _)| *k == json::Key::Str(n.to_string()))
            .map(|(_, v)| v.clone())
    };
    let name = asset_name(row, version);
    let asset = match lookup(&name) {
        None => return Err(Stop::NotReady(format!("{} has no {} yet", tag, name))),
        Some(a) => a,
    };
    let sidecar = lookup(&format!("{}.sha256", name));
    let (sha, size, manifest) = check_asset_zip(
        row, tag, version, &name, &asset, sidecar, release, work, oldest, None,
    )?;
    Ok((meta, sha, size, manifest))
}

type ArchZip = (String, String, String, usize, Value);

fn checked_arch_zips(
    row: &Value,
    tag: &str,
    version: &str,
    meta: &Value,
    release: &dyn Release,
    work: &Path,
    oldest: macho::Version,
) -> BRes<Option<Vec<ArchZip>>> {
    let Some(Value::Obj(arches)) = row.field("architectures") else {
        return Ok(None);
    };
    if arches.is_empty() {
        return Ok(None);
    }
    let assets = assets_by_name(meta)?;
    let lookup = |n: &str| {
        assets
            .iter()
            .find(|(k, _)| *k == json::Key::Str(n.to_string()))
            .map(|(_, v)| v.clone())
    };
    let mut all_present = true;
    let mut out = Vec::new();
    for (arch, pattern) in arches {
        let name = arch_asset_name(pattern.as_str().unwrap_or(""), version);
        let Some(asset) = lookup(&name) else {
            all_present = false;
            continue;
        };
        let sidecar = lookup(&format!("{}.sha256", name));
        let (sha, size, manifest) = check_asset_zip(
            row,
            tag,
            version,
            &name,
            &asset,
            sidecar,
            release,
            work,
            oldest,
            Some(arch.as_str()),
        )?;
        out.push((
            arch.clone(),
            asset_download_url(row, tag, &name),
            sha,
            size,
            manifest,
        ));
    }
    if all_present && !out.is_empty() {
        Ok(Some(out))
    } else {
        Ok(None)
    }
}

// --- The entry ----------------------------------------------------------------

fn d_get<'a>(d: &'a Value, key: &str) -> Option<&'a Value> {
    d.field(key)
}

/// `from_manifest(entry, manifest)`: sets what an entry copies from its
/// manifest; the names of the fields that changed.
pub fn from_manifest(entry: &mut Value, manifest: &Value) -> Res<Vec<String>> {
    let contributes = manifest.get_or("contributes", Value::Obj(Dict::new()))?;
    let mut commands = Vec::new();
    for c in contributes
        .get_or("commands", Value::Arr(vec![]))?
        .py_iter()?
    {
        commands.push(json::dict(vec![
            ("id", c.get_v("id")?),
            ("title", c.get_v("title")?),
        ]));
    }
    let mut wanted: Vec<(&str, Value)> = vec![
        ("name", manifest.get_v("name")?),
        ("publisher", manifest.get_v("publisher")?),
        ("protocol", manifest.get_v("protocol")?),
        ("summary", manifest.get_v("description")?),
        (
            "uses",
            Value::Arr(manifest.get_or("uses", Value::Arr(vec![]))?.py_iter()?),
        ),
        ("commands", Value::Arr(commands)),
    ];
    if d_get(entry, "panels").is_some() {
        wanted.push(("panels", rules::manifest_panels(manifest)?));
    }
    let mut changed = Vec::new();
    for (field, value) in wanted {
        let same = if field == "uses" {
            let mine = entry.get_or("uses", Value::Arr(vec![]))?.py_iter()?;
            let a = json::py_sorted(&mine)?;
            let b = json::py_sorted(value.as_list().unwrap())?;
            json::py_eq(&Value::Arr(a), &Value::Arr(b))
        } else {
            json::py_eq(&entry.get_v(field)?, &value)
        };
        if !same {
            if let Value::Obj(d) = entry {
                d.dict_insert(field, value);
            }
            changed.push(field.to_string());
        }
    }
    Ok(changed)
}

fn ticks(items: &[Value]) -> String {
    items
        .iter()
        .map(|u| format!("`{}`", u.py_str()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `for_a_person(old, new, manifest)`: why the pull request waits.
pub fn for_a_person(old: &Value, new: &Value, manifest: &Value) -> Res<Vec<String>> {
    let mut reasons = Vec::new();
    let old_uses = old.get_or("uses", Value::Arr(vec![]))?;
    let new_uses = new.get_or("uses", Value::Arr(vec![]))?;
    let mut added = Vec::new();
    for u in new_uses.py_iter()? {
        if !old_uses.py_contains(&u)? {
            added.push(u);
        }
    }
    let mut removed = Vec::new();
    for u in old_uses.py_iter()? {
        if !new_uses.py_contains(&u)? {
            removed.push(u);
        }
    }
    if !added.is_empty() {
        reasons.push(format!(
            "It asks for a service it did not ask for before: {}. Read what its source does with it.",
            ticks(&added)
        ));
    }
    if !removed.is_empty() {
        reasons.push(format!("It no longer asks for {}.", ticks(&removed)));
    }
    let ids = |v: &Value| -> Res<Vec<Value>> {
        let mut out = Vec::new();
        for c in v.get_or("commands", Value::Arr(vec![]))?.py_iter()? {
            out.push(c.at("id")?.clone());
        }
        Ok(out)
    };
    let old_ids = Value::Arr(ids(old)?);
    let new_ids = Value::Arr(ids(new)?);
    let added: Vec<Value> = new_ids
        .as_list()
        .unwrap()
        .iter()
        .filter(|c| !old_ids.py_contains(c).unwrap_or(false))
        .cloned()
        .collect();
    let removed: Vec<Value> = old_ids
        .as_list()
        .unwrap()
        .iter()
        .filter(|c| !new_ids.py_contains(c).unwrap_or(false))
        .cloned()
        .collect();
    if !added.is_empty() {
        reasons.push(format!("It offers new commands: {}.", ticks(&added)));
    }
    if !removed.is_empty() {
        reasons.push(format!("It no longer offers {}.", ticks(&removed)));
    }
    if let Some(old_panels) = d_get(old, "panels") {
        let new_panels = new.get_v("panels")?;
        if !json::py_eq(old_panels, &new_panels) {
            reasons.push(format!(
                "Its panels changed from {} to {}.",
                json::dumps_plain(old_panels),
                json::dumps_plain(&new_panels)
            ));
        }
    }
    if !json::py_eq(&old.get_v("protocol")?, &new.get_v("protocol")?) {
        reasons.push(format!(
            "Its protocol changed from {} to {}.",
            old.get_v("protocol")?.py_str(),
            new.get_v("protocol")?.py_str()
        ));
    }
    if !json::py_eq(&old.get_v("publisher")?, &new.get_v("publisher")?) {
        reasons.push(format!(
            "It says it comes from {}, not {}. Check that is who made it.",
            new.get_v("publisher")?.repr(),
            old.get_v("publisher")?.repr()
        ));
    }
    if d_get(old, "panels").is_none()
        && manifest
            .get_or("contributes", Value::Obj(Dict::new()))?
            .get_v("panels")?
            .truthy()
    {
        reasons.push(
            "The manifest draws panels the entry does not list; add `panels` by hand if the catalog should show them."
                .into(),
        );
    }
    Ok(reasons)
}

/// `floor_notes(manifest, floor)`.
pub fn floor_notes(manifest: &Value, floor: &Value) -> Res<Vec<String>> {
    let mut notes = Vec::new();
    // Python evaluates each feature's lambda in turn, then compares.
    let m = manifest;
    let checks: [&dyn Fn() -> Res<bool>; 4] = [
        &|| Ok(json::py_eq(&m.get_v("protocol")?, &json::s("2"))),
        &|| {
            m.get_or("contributes", Value::Obj(Dict::new()))?
                .contains_str("status")
        },
        &|| {
            for p in m.get_or("preferences", Value::Arr(vec![]))?.py_iter()? {
                if p.contains_str("options")? {
                    return Ok(true);
                }
            }
            Ok(false)
        },
        &|| {
            Ok(m.get_or("contributes", Value::Obj(Dict::new()))?
                .get_or("status", Value::Obj(Dict::new()))?
                .get_v("activity")?
                .truthy())
        },
    ];
    let meta = [
        ("protocol 2", "3.45.0", "an older app refuses the tool"),
        (
            "a status mark on the closed island (`contributes.status`)",
            "3.48.0",
            "an older app ignores it and shows no mark",
        ),
        (
            "a preference drawn as a menu (`options`)",
            "3.48.0",
            "an older app draws a text field",
        ),
        (
            "a few words beside the status (`contributes.status.activity`)",
            "3.50.0",
            "an older app leaves the words out",
        ),
    ];
    for (check, (what, since, older)) in checks.iter().zip(meta) {
        if check()? {
            let floor_v = rules::semver(floor)?.ok_or_else(|| {
                Crash::new(
                    "TypeError",
                    "'>' not supported between instances of 'tuple' and 'NoneType'",
                )
            })?;
            if semver_of(since).unwrap() > floor_v {
                notes.push(format!(
                    "It declares {}, which Vitruvian {} draws; {}.",
                    what, since, older
                ));
            }
        }
    }
    Ok(notes)
}

/// `next_generated(previous, now)`.
pub fn next_generated(previous: &Value, now: i64) -> Res<String> {
    let mut stamp = now;
    if let Some(before) = rules::generated(&json::dict(vec![("generated", previous.clone())])) {
        if stamp <= before {
            stamp = before + 1;
        }
    }
    if stamp >= 253402300800 {
        return Err(Crash::new("OverflowError", "date value out of range"));
    }
    Ok(timefmt::format(stamp))
}

// --- tools.json, written the way it is written by hand -------------------------

/// `dumps(value)`: tools.json's own layout.
pub fn dumps(value: &Value, indent: usize) -> String {
    let pad = "  ".repeat(indent);
    let inner = "  ".repeat(indent + 1);
    match value {
        Value::Obj(d) => {
            if d.is_empty() {
                return "{}".into();
            }
            let items: Vec<String> = d
                .iter()
                .map(|(k, v)| {
                    format!(
                        "{}{}: {}",
                        inner,
                        json::quote(k, false),
                        dumps(v, indent + 1)
                    )
                })
                .collect();
            format!("{{\n{}\n{}}}", items.join(",\n"), pad)
        }
        Value::Arr(l) => {
            if l.iter()
                .all(|v| !matches!(v, Value::Obj(_) | Value::Arr(_)))
            {
                let items: Vec<String> = l.iter().map(|v| json::dumps(v, None, false)).collect();
                return format!("[{}]", items.join(", "));
            }
            let items: Vec<String> = l
                .iter()
                .map(|v| format!("{}{}", inner, dumps(v, indent + 1)))
                .collect();
            format!("[\n{}\n{}]", items.join(",\n"), pad)
        }
        other => json::dumps(other, None, false),
    }
}

/// `schema_problems(root, catalog)`.
pub fn schema_problems(root: &str, catalog: &Value) -> Res<Vec<String>> {
    let schema_doc = json::loads(&pyerr::read_text(&pypath::join(root, SCHEMA))?)?;
    Ok(schema::Validator::new(&schema_doc)
        .iter_errors(catalog)
        .into_iter()
        .map(|e| format!("schema: {}: {}", e.path_text(), e.message))
        .collect())
}

/// `write_site(root)`.
pub fn write_site(root: &str) -> Res<()> {
    for (path, data) in catalogue::outputs(Path::new(root))? {
        let full = pypath::join(root, &path);
        if let Some(parent) = Path::new(&full).parent() {
            std::fs::create_dir_all(parent).map_err(|e| pyerr::os_stop(&e, parent))?;
        }
        pyerr::write_bytes(&full, &data)?;
        println!("wrote {}", path);
    }
    Ok(())
}

// --- bump ---------------------------------------------------------------------

pub fn short(sha: &str) -> String {
    let c: Vec<char> = sha.chars().collect();
    let head: String = c.iter().take(8).collect();
    let tail: String = c[c.len().saturating_sub(4)..].iter().collect();
    format!("{}…{}", head, tail)
}

#[allow(clippy::too_many_arguments)]
fn body_for(
    row: &Value,
    tag: &str,
    entry: &Value,
    previous: &str,
    size: usize,
    sha: &str,
    changed: &[String],
    notes: &[String],
    waits: &[String],
    links: (&str, &str),
) -> Res<String> {
    let name = py::path(entry, &["name", "en"])?.py_str();
    let version = entry.at("version")?.py_str();
    let (release_url, compare_url) = links;
    let mut lines = vec![
        format!(
            "The tool catalog now offers {} {}. It offered {}.",
            name, version, previous
        ),
        String::new(),
    ];
    if !waits.is_empty() {
        lines.push("**This one waits for a person** (label `needs-human`):".into());
        lines.push(String::new());
        lines.extend(waits.iter().map(|r| format!("- {}", r)));
        lines.push(String::new());
    } else {
        lines.push("Nothing a person must read changed, so it merges itself once **catalog-check** passes on it and its other checks are green.".into());
        lines.push(String::new());
        lines.push(AUTOMERGE_MARK.into());
        lines.push(String::new());
    }
    lines.push(format!(
        "- **The release:** [{}]({}). **What changed in the source:** [{}{}...{}]({}).",
        tag,
        release_url,
        f(row, "tagPrefix"),
        previous,
        tag,
        compare_url
    ));
    lines.push(format!(
        "- **The download:** `{}`, {} bytes, SHA-256 `{}`, uploaded by `{}`.",
        asset_name(row, &version),
        size,
        short(sha),
        f(row, "uploader")
    ));
    if let Some(Value::Obj(dls)) = entry.field("downloads") {
        let parts: Vec<String> = dls
            .iter()
            .filter_map(|(arch, dl)| {
                let sz = dl.field("size")?.py_str();
                let s = dl.field("sha256")?.py_str();
                Some(format!(
                    "`{}` ({} bytes, SHA-256 `{}`)",
                    arch,
                    sz,
                    short(&s)
                ))
            })
            .collect();
        if !parts.is_empty() {
            lines.push(format!(
                "- **Per-architecture downloads:** {}.",
                parts.join(", ")
            ));
        }
    }
    if !changed.is_empty() {
        let fields: Vec<String> = changed.iter().map(|f| format!("`{}`", f)).collect();
        lines.push(format!(
            "- **Also copied from the tool's manifest**, as an entry says what its manifest says: {}.",
            fields.join(", ")
        ));
    }
    let floor = entry.at("minimumAppVersion")?.py_str();
    if !notes.is_empty() {
        lines.push(format!(
            "- **Oldest app version stays {}.** {}",
            floor,
            notes.join(" ")
        ));
    } else {
        lines.push(format!(
            "- **Oldest app version stays {}:** the manifest declares nothing an app that old lacks.",
            floor
        ));
    }
    for l in [
        "- **Website data:** `_data/tools.yml` is regenerated, as `bazel run //tools/sync-site-tools:sync` writes it.",
        "",
        "**What the checks prove, and what they don't:** they prove this is the file the release's own workflow uploaded, unchanged, and that it is a tool for every Mac the app runs on; they do not prove the release's code is safe, which is what the source link above is for.",
        "",
        "Checked by `bazel run //catalog:bump` before this opened: the uploader; the zip's size and SHA-256 against GitHub's record and the release's `.sha256`; a zip that unpacks safely; each program's oldest macOS and its architectures; the manifest's id and version; any present per-architecture zips by the same checks (requiring each Mach-O to contain its architecture); the catalog's schema and rules. **catalog-check** downloads it again (and each listed per-architecture zip) and runs `vitruvian-tool validate`; auto-merge is armed only once that passes.",
        "",
        "After the merge, catalog-publish signs the list and opens the pull request for the website. Opened by the catalog-bump workflow.",
    ] {
        lines.push(l.into());
    }
    Ok(lines.join("\n") + "\n")
}

/// `bump(root, sources, tool_id, tag, release, now)`.
pub fn bump(
    root: &str,
    sources: &Value,
    tool_id: &str,
    tag: &str,
    release: &dyn Release,
    now: i64,
) -> BRes<Value> {
    let row = row_for(sources, tool_id)?;
    let version = match version_of(&row, tag) {
        None => {
            return Err(refused(format!(
                "{} is not a tag of {}: its tags are {}<version>",
                tag,
                tool_id,
                f(&row, "tagPrefix")
            )))
        }
        Some(v) => v,
    };
    let (_, mut catalog) = rules::load(Path::new(&pypath::join(root, CATALOG)))?;
    let mut index = None;
    for (i, t) in catalog.at("tools")?.py_iter()?.iter().enumerate() {
        if json::py_eq(t.at("id")?, &json::s(tool_id)) {
            index = Some(i);
            break;
        }
    }
    let index = match index {
        None => {
            return Err(Stop::NotListed(format!(
                "{} is not in the catalog yet; listing it the first time is a pull request by hand (catalog/README.md)",
                tool_id
            )))
        }
        Some(i) => i,
    };
    let entry = catalog.at("tools")?.as_list().unwrap()[index].clone();
    let previous_v = entry.at("version")?.clone();
    let previous = previous_v.py_str();
    if branch_re().match_(&branch_for(tool_id, &version)).is_none() {
        return Err(refused(format!(
            "{} is not a bump branch: X.Y.Z releases only",
            branch_for(tool_id, &version)
        )));
    }
    let prev_semver = rules::semver(&previous_v)?.ok_or_else(|| {
        Crash::new(
            "TypeError",
            "'<' not supported between instances of 'tuple' and 'NoneType'",
        )
    })?;
    if semver_of(&version).unwrap() < prev_semver {
        return Err(refused(format!(
            "the catalog lists {}, newer than {}",
            previous, version
        )));
    }

    let oldest = app_oldest_macos(root)?;
    let (meta, sha, size, manifest, arch_zips) = {
        let work = TempDir::new().map_err(|e| Crash::os(&e, Some("tmp")))?;
        let (meta, sha, size, manifest) =
            checked_zip(&row, tag, &version, release, work.path(), oldest)?;
        let arch_zips =
            checked_arch_zips(&row, tag, &version, &meta, release, work.path(), oldest)?;
        (meta, sha, size, manifest, arch_zips)
    };

    let url = download_url(&row, tag, &version);
    let download = json::dict(vec![
        ("url", json::s(&url)),
        ("sha256", json::s(&sha)),
        ("size", json::int(size as i128)),
    ]);
    let per_arch_downloads = arch_zips.as_ref().map(|items| {
        Value::Obj(
            items
                .iter()
                .map(|(arch, u, s, sz, _)| {
                    (
                        arch.clone(),
                        json::dict(vec![
                            ("url", json::s(u)),
                            ("sha256", json::s(s)),
                            ("size", json::int(*sz as i128)),
                        ]),
                    )
                })
                .collect(),
        )
    });
    if version == previous && matches!(previous_v, Value::Str(_)) {
        let same_downloads = match (entry.field("downloads"), per_arch_downloads.as_ref()) {
            (None, None) => true,
            (Some(a), Some(b)) => json::py_eq(a, b),
            _ => false,
        };
        if json::py_eq(entry.at("download")?, &download) && same_downloads {
            return Ok(json::dict(vec![
                ("status", json::s("current")),
                ("id", json::s(tool_id)),
                ("version", json::s(&version)),
            ]));
        }
        return Err(refused(format!(
            "the catalog lists {} with another download; the release's zip changed after it was listed, or the entry was edited by hand",
            version
        )));
    }

    let mut new = entry.clone();
    if let Value::Obj(d) = &mut new {
        d.dict_insert("version", json::s(&version));
        d.dict_insert("download", download);
        match per_arch_downloads {
            Some(dls) => {
                if d.dict_contains("downloads") {
                    d.dict_insert("downloads", dls);
                } else if let Some(pos) = d.iter().position(|(k, _)| k == "download") {
                    d.insert(pos + 1, ("downloads".to_string(), dls));
                } else {
                    d.dict_insert("downloads", dls);
                }
            }
            None => {
                d.retain(|(k, _)| k != "downloads");
            }
        }
    }
    let changed = from_manifest(&mut new, &manifest)?;
    if let Value::Obj(c) = &mut catalog {
        if let Some(Value::Arr(tools)) = c.dict_get_mut("tools") {
            tools[index] = new.clone();
        }
        let next = next_generated(&c.dict_at("generated")?.clone(), now)?;
        c.dict_insert("generated", json::s(next));
    }

    let mut problems = schema_problems(root, &catalog)?;
    problems.extend(rules::problems(&catalog)?);
    problems.extend(rules::manifest_problems(&new, &manifest)?);
    if let Some(items) = &arch_zips {
        for (arch, _, _, _, arch_manifest) in items {
            for problem in rules::manifest_problems(&new, arch_manifest)? {
                problems.push(format!("downloads.{}: {}", arch, problem));
            }
        }
    }
    if !problems.is_empty() {
        return Err(Stop::Refused(problems));
    }

    pyerr::write_bytes(
        &pypath::join(root, CATALOG),
        (dumps(&catalog, 0) + "\n").as_bytes(),
    )?;
    println!("wrote {}: {} {} -> {}", CATALOG, tool_id, previous, version);
    write_site(root)?;
    let waits = for_a_person(&entry, &new, &manifest)?;
    let html = meta.get_v("html_url")?;
    let release_url = if html.truthy() {
        html.py_str()
    } else {
        format!(
            "https://github.com/{}/releases/tag/{}",
            f(&row, "repo"),
            tag
        )
    };
    let compare_url = format!(
        "https://github.com/{}/compare/{}{}...{}",
        f(&row, "repo"),
        f(&row, "tagPrefix"),
        previous,
        tag
    );
    let notes = floor_notes(&manifest, new.at("minimumAppVersion")?)?;
    let body = body_for(
        &row,
        tag,
        &new,
        &previous,
        size,
        &sha,
        &changed,
        &notes,
        &waits,
        (&release_url, &compare_url),
    )?;
    Ok(json::dict(vec![
        ("status", json::s("bumped")),
        ("id", json::s(tool_id)),
        ("version", json::s(&version)),
        ("previous", json::s(&previous)),
        ("tag", json::s(tag)),
        ("branch", json::s(branch_for(tool_id, &version))),
        (
            "title",
            json::s(format!(
                "feat(catalog): {} {}",
                py::path(&new, &["name", "en"])?.py_str(),
                version
            )),
        ),
        ("automerge", Value::Bool(waits.is_empty())),
        ("body", json::s(body)),
    ]))
}

// --- plan ---------------------------------------------------------------------

pub fn refused_title(tool_id: &str, version: &str) -> String {
    format!("catalog-bump refused {} {}", tool_id, version)
}

/// What plan and automerge ask GitHub.
pub trait GitHub {
    fn tags(&self, repo: &str, prefix: &str) -> Res<Vec<String>>;
    fn release(&self, repo: &str, tag: &str) -> Res<Option<Value>>;
    fn pull(&self, branch: &str) -> Res<Value>;
    fn compare(&self, head: &str, base: &str) -> Res<Value>;
    fn pull_view(&self, number: &str) -> Res<Value>;
    fn enable_auto(&self, number: &str, sha: &str) -> Res<()>;
    fn disable_auto(&self, number: &str) -> Res<()>;
    fn add_label(&self, number: &str, label: &str) -> Res<()>;
    fn refused_open(&self, title: &str) -> Res<bool>;
    fn comment_once(&self, number: &str, mark: &str, text: &str) -> Res<bool>;
}

/// `settle_mergeable(pull, fetch, sleep)`.
pub fn settle_mergeable(
    mut pull: Value,
    fetch: &dyn Fn() -> Res<Value>,
    sleep: &dyn Fn(u64),
) -> Res<Value> {
    for _ in 0..MERGEABLE_TRIES {
        if !pull.truthy()
            || !json::py_eq(&pull.get_v("state")?, &json::s("OPEN"))
            || !json::py_eq(&pull.get_v("mergeable")?, &json::s("UNKNOWN"))
        {
            break;
        }
        sleep(MERGEABLE_WAIT);
        pull = fetch()?;
    }
    Ok(pull)
}

fn str_is(v: &Value, s: &str) -> bool {
    json::py_eq(v, &json::s(s))
}

/// `plan(catalog, sources, github)`.
pub fn plan(
    catalog: &Value,
    sources: &Value,
    github: &dyn GitHub,
    sleep: &dyn Fn(u64),
) -> Res<Vec<Value>> {
    let mut listed: Vec<(json::Key, Value)> = Vec::new();
    for t in catalog.at("tools")?.py_iter()? {
        let k = json::key(t.at("id")?)?;
        match listed.iter_mut().find(|(ek, _)| *ek == k) {
            Some(slot) => slot.1 = t,
            None => listed.push((k, t)),
        }
    }
    let mut found = Vec::new();
    for row in sources.at("sources")?.py_iter()? {
        let id = f(&row, "id");
        let entry = match listed
            .iter()
            .find(|(k, _)| *k == json::Key::Str(id.clone()))
        {
            None => {
                notice(&format!(
                    "{} is not in the catalog yet: the first listing is by hand.",
                    id
                ));
                continue;
            }
            Some((_, e)) => e.clone(),
        };
        let floor = rules::semver(entry.at("version")?)?;
        let mut versions: Vec<(SemVer, String, String)> = Vec::new();
        for tag in github.tags(&f(&row, "repo"), &f(&row, "tagPrefix"))? {
            if let Some(v) = version_of(&row, &tag) {
                let key = semver_of(&v).unwrap();
                if !key.is_prerelease() {
                    versions.push((key, v, tag));
                }
            }
        }
        // sorted(..., reverse=True): stable, so equal keys keep their order.
        versions.sort_by(|a, b| b.cmp(a));
        let mut newest = None;
        for (key, version, tag) in &versions {
            let floor = floor.clone().ok_or_else(|| {
                Crash::new(
                    "TypeError",
                    "'<=' not supported between instances of 'tuple' and 'NoneType'",
                )
            })?;
            if *key <= floor {
                break;
            }
            let release = github.release(&f(&row, "repo"), tag)?;
            if let Some(r) = release {
                if r.truthy() && !r.get_v("draft")?.truthy() && !r.get_v("prerelease")?.truthy() {
                    newest = Some((tag.clone(), version.clone(), r));
                    break;
                }
            }
        }
        let (tag, version, release) = match newest {
            None => {
                println!(
                    "{}: the catalog lists {}, the newest release.",
                    id,
                    entry.at("version")?.py_str()
                );
                continue;
            }
            Some(n) => n,
        };
        let zip_name = asset_name(&row, &version);
        let mut names = Vec::new();
        for a in release.get_or("assets", Value::Arr(vec![]))?.py_iter()? {
            names.push(json::key(&a.get_v("name")?)?);
        }
        if !names.contains(&json::Key::Str(zip_name.clone())) {
            notice(&format!(
                "{}: {} has no {} yet; skipped.",
                id, tag, zip_name
            ));
            continue;
        }
        if github.refused_open(&refused_title(&id, &version))? {
            notice(&format!(
                "{} {}: refused before, and its issue '{}' is open; skipped. Close the issue to try again.",
                id,
                version,
                refused_title(&id, &version)
            ));
            continue;
        }
        let branch = branch_for(&id, &version);
        let pull = settle_mergeable(github.pull(&branch)?, &|| github.pull(&branch), sleep)?;
        let state = if pull.truthy() {
            pull.get_v("state")?
        } else {
            Value::Null
        };
        let number = || -> Res<String> { Ok(pull.at("number")?.py_str()) };
        if str_is(&state, "OPEN") && str_is(&pull.get_v("mergeable")?, "UNKNOWN") {
            notice(&format!(
                "{} {}: GitHub still has not said whether #{} merges after {} seconds; left alone, the next run looks again.",
                id,
                version,
                number()?,
                MERGEABLE_TRIES as u64 * MERGEABLE_WAIT
            ));
            continue;
        }
        if str_is(&state, "OPEN") && !str_is(&pull.get_v("mergeable")?, "CONFLICTING") {
            println!("{} {}: pull request #{} is open.", id, version, number()?);
            continue;
        }
        if str_is(&state, "CLOSED") || str_is(&state, "MERGED") {
            notice(&format!(
                "{} {}: pull request #{} was {}; skipped. Reopen it, or run catalog-bump by hand with the tag.",
                id,
                version,
                number()?,
                if str_is(&state, "CLOSED") { "closed without merging" } else { "merged" }
            ));
            continue;
        }
        if str_is(&state, "OPEN") {
            let others = foreign(&github.compare(&branch, "main")?, &id, &version)?;
            if !others.is_empty() {
                github.comment_once(
                    &number()?,
                    FOREIGN_MARK,
                    &format!(
                        "This pull request no longer merges with main, and its branch holds commits catalog-bump did not write: {}. catalog-bump will not rebuild it over them. Rebase it by hand, or close it and run catalog-bump with the tag {}.",
                        others.join(", "),
                        tag
                    ),
                )?;
                notice(&format!(
                    "{} {}: #{} has a person's commits and no longer merges; left for a person.",
                    id,
                    version,
                    number()?
                ));
                continue;
            }
        }
        println!(
            "{}: {} is newer than the catalog's {}.",
            id,
            tag,
            entry.at("version")?.py_str()
        );
        found.push(json::dict(vec![
            ("id", json::s(&id)),
            ("tag", json::s(&tag)),
        ]));
    }
    Ok(found)
}

fn home() -> String {
    std::env::var("GITHUB_REPOSITORY").unwrap_or_else(|_| HOME_REPO.into())
}

/// How reading a release from GitHub can fail.
pub enum ReleaseError {
    /// Non-2xx HTTP response (status, lowercased headers, body) reusing `crate::http::Response`.
    Http(crate::http::Response),
    /// Network or I/O error with no HTTP response.
    Io(String),
    /// Fatal non-HTTP failure (e.g. malformed JSON on 200, missing `gh` auth).
    Other(Crash),
}

impl std::fmt::Debug for ReleaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReleaseError::Http(resp) => f
                .debug_struct("Http")
                .field("code", &resp.code)
                .field("headers", &resp.headers)
                .field("body_len", &resp.body.len())
                .finish(),
            ReleaseError::Io(msg) => f.debug_tuple("Io").field(msg).finish(),
            ReleaseError::Other(c) => f.debug_tuple("Other").field(c).finish(),
        }
    }
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    let mut i = 0;
    while i + 1 < buf.len() {
        if i + 3 < buf.len() && &buf[i..i + 4] == b"\r\n\r\n" {
            return Some((i, 4));
        }
        if &buf[i..i + 2] == b"\n\n" {
            return Some((i, 2));
        }
        i += 1;
    }
    None
}

fn parse_gh_api_response(stdout: &[u8]) -> Option<crate::http::Response> {
    let mut rest = stdout;
    loop {
        if !rest.starts_with(b"HTTP/") {
            return None;
        }
        let (end, sep) = find_header_end(rest)?;
        let head = String::from_utf8_lossy(&rest[..end]);
        let body = &rest[end + sep..];
        let mut lines = head.lines();
        let status_line = lines.next()?;
        let code: u16 = status_line.split_whitespace().nth(1)?.parse().ok()?;
        let mut headers = Vec::new();
        for line in lines {
            let line = line.trim_end_matches('\r');
            if let Some((k, v)) = line.split_once(':') {
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
            }
        }
        let is_intermediate = (100..200).contains(&code)
            || status_line
                .to_ascii_lowercase()
                .contains("connection established");
        if is_intermediate && body.starts_with(b"HTTP/") {
            rest = body;
            continue;
        }
        return Some(crate::http::Response {
            code,
            headers,
            body: body.to_vec(),
        });
    }
}

fn extract_gh_http_status(text: &str) -> Option<u16> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 8 <= bytes.len() {
        if text[i..].starts_with("HTTP ") {
            let after = &text[i + 5..];
            if after.len() >= 3 && after.as_bytes()[..3].iter().all(|b| b.is_ascii_digit()) {
                let tail_ok = after.len() == 3
                    || matches!(after.as_bytes()[3], b')' | b':' | b' ' | b'\r' | b'\n');
                if tail_ok {
                    if let Ok(code) = after[..3].parse::<u16>() {
                        if (100..=599).contains(&code) {
                            return Some(code);
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn first_nonempty_line(text: &str) -> Option<String> {
    text.lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .map(String::from)
}

fn parse_gh_release_output(
    repo: &str,
    tag: &str,
    success: bool,
    stdout: &[u8],
    stderr: &[u8],
) -> Result<Option<Value>, ReleaseError> {
    if let Some(resp) = parse_gh_api_response(stdout) {
        if success && (200..300).contains(&resp.code) {
            return json::loads_bytes(&resp.body)
                .map(Some)
                .map_err(ReleaseError::Other);
        }
        if resp.code == 404 {
            return Ok(None);
        }
        return Err(ReleaseError::Http(resp));
    }
    if success {
        return json::loads_bytes(stdout)
            .map(Some)
            .map_err(ReleaseError::Other);
    }
    let stderr_text = String::from_utf8_lossy(stderr);
    let stdout_text = String::from_utf8_lossy(stdout);
    if let Some(code) =
        extract_gh_http_status(&stderr_text).or_else(|| extract_gh_http_status(&stdout_text))
    {
        if code == 404 {
            return Ok(None);
        }
        return Err(ReleaseError::Http(crate::http::Response {
            code,
            headers: Vec::new(),
            body: if !stdout.is_empty() {
                stdout.to_vec()
            } else {
                stderr.to_vec()
            },
        }));
    }
    let both: Vec<u8> = [stdout, stderr].concat();
    if both.windows(9).any(|w| w == b"Not Found") {
        return Ok(None);
    }
    let detail = first_nonempty_line(&stderr_text)
        .or_else(|| first_nonempty_line(&stdout_text))
        .unwrap_or_else(|| "gh api failed".to_string());
    let lower = format!("{}\n{}", stderr_text, stdout_text).to_ascii_lowercase();
    if lower.contains("gh auth login") || lower.contains("authentication required") {
        return Err(ReleaseError::Other(Crash::system_exit(format!(
            "could not read the release {} of {}: {}",
            tag, repo, detail
        ))));
    }
    Err(ReleaseError::Io(detail))
}

/// Fetches a release from GitHub via `gh api --include`, preserving HTTP status
/// and headers so callers can distinguish transient errors from fatal ones.
pub fn gh_release_fetch(repo: &str, tag: &str) -> Result<Option<Value>, ReleaseError> {
    let done = std::process::Command::new("gh")
        .args([
            "api",
            "--include",
            &format!("repos/{}/releases/tags/{}", repo, tag),
        ])
        .stdin(std::process::Stdio::inherit())
        .output()
        .map_err(|e| ReleaseError::Io(format!("gh: {}", pyerr::os_error_plain(&e))))?;
    parse_gh_release_output(repo, tag, done.status.success(), &done.stdout, &done.stderr)
}

/// `gh_release(repo, tag)`.
pub fn gh_release(repo: &str, tag: &str) -> Res<Option<Value>> {
    match gh_release_fetch(repo, tag) {
        Ok(v) => Ok(v),
        Err(ReleaseError::Other(c)) => Err(c),
        Err(ReleaseError::Http(ref resp)) => {
            eprintln!("{}", http_error_summary(resp));
            Err(Crash::system_exit(format!(
                "could not read the release {} of {}",
                tag, repo
            )))
        }
        Err(ReleaseError::Io(ref msg)) => {
            eprintln!("{}", msg);
            Err(Crash::system_exit(format!(
                "could not read the release {} of {}",
                tag, repo
            )))
        }
    }
}

fn is_rate_limited_403(resp: &crate::http::Response) -> bool {
    if resp.headers.iter().any(|(k, v)| {
        (k.eq_ignore_ascii_case("x-ratelimit-remaining") && v.trim() == "0")
            || v.to_ascii_lowercase().contains("rate limit")
    }) {
        return true;
    }
    String::from_utf8_lossy(&resp.body)
        .to_ascii_lowercase()
        .contains("rate limit")
}

fn http_error_summary(resp: &crate::http::Response) -> String {
    if let Ok(parsed) = json::loads_bytes(&resp.body) {
        if let Some(Value::Str(msg)) = parsed.field("message") {
            let clean = msg.replace(['\r', '\n'], " ");
            let clean = clean.trim();
            if !clean.is_empty() {
                return format!("HTTP {}: {}", resp.code, clean);
            }
        }
    }
    if resp.code == 403 && is_rate_limited_403(resp) {
        return "HTTP 403 (rate limit)".to_string();
    }
    format!("HTTP {}", resp.code)
}

enum FetchAction {
    NotFound,
    Transient(String),
    Fatal(Crash),
}

fn classify_release_error(repo: &str, tag: &str, err: ReleaseError) -> FetchAction {
    match err {
        ReleaseError::Io(msg) => {
            let clean = msg.replace(['\r', '\n'], " ");
            let clean = clean.trim();
            let detail = if clean.is_empty() {
                "network or IO error".to_string()
            } else {
                clean.to_string()
            };
            FetchAction::Transient(detail)
        }
        ReleaseError::Http(resp) => {
            if resp.code == 404 {
                return FetchAction::NotFound;
            }
            if (200..=299).contains(&resp.code)
                || (500..=599).contains(&resp.code)
                || resp.code == 429
                || (resp.code == 403 && is_rate_limited_403(&resp))
            {
                return FetchAction::Transient(http_error_summary(&resp));
            }
            FetchAction::Fatal(Crash::system_exit(format!(
                "could not read the release {} of {}: {}",
                tag,
                repo,
                http_error_summary(&resp)
            )))
        }
        ReleaseError::Other(c) => FetchAction::Fatal(c),
    }
}

// --- await --------------------------------------------------------------------

/// Reads a single-entry `.release-please-manifest.json` and returns its version.
pub fn read_release_manifest(path: &str) -> Res<String> {
    let data = json::loads(&pyerr::read_text(path)?)?;
    let entries = match &data {
        Value::Obj(entries) if entries.len() == 1 => entries,
        _ => {
            return Err(Crash::system_exit(format!(
                "{}: expected a single-entry JSON object",
                path
            )))
        }
    };
    let (_, value) = &entries[0];
    match value {
        Value::Str(version) if semver_of(version).is_some() => Ok(version.clone()),
        Value::Str(version) => Err(Crash::system_exit(format!(
            "{}: expected a semver version, got {:?}",
            path, version
        ))),
        _ => Err(Crash::system_exit(format!(
            "{}: expected a semver string version",
            path
        ))),
    }
}

/// Every asset name (zip + `.sha256` sidecar) `bump` needs for `row` at `version`.
pub fn expected_await_assets(row: &Value, version: &str) -> Vec<String> {
    let mut expected = Vec::new();
    let main = asset_name(row, version);
    expected.push(format!("{}.sha256", main));
    expected.insert(0, main);
    if let Some(Value::Obj(arches)) = row.field("architectures") {
        for (_arch, pattern) in arches {
            let arch_zip = arch_asset_name(pattern.as_str().unwrap_or(""), version);
            expected.push(arch_zip.clone());
            expected.push(format!("{}.sha256", arch_zip));
        }
    }
    expected
}

fn missing_release_assets(meta: Option<&Value>, expected: &[String]) -> Res<(bool, Vec<String>)> {
    let Some(m) = meta else {
        return Ok((true, expected.to_vec()));
    };
    if m.get_v("draft")?.truthy() || m.get_v("prerelease")?.truthy() {
        return Ok((true, expected.to_vec()));
    }
    let assets = assets_by_name(m)?;
    let present = |name: &str| {
        assets
            .iter()
            .any(|(k, _)| *k == json::Key::Str(name.to_string()))
    };
    let missing: Vec<String> = expected
        .iter()
        .filter(|name| !present(name))
        .cloned()
        .collect();
    Ok((false, missing))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwaitOutcome {
    pub lines: Vec<String>,
    pub ready: bool,
    pub timed_out: bool,
}

struct PendingAwait {
    id: String,
    repo: String,
    version: String,
    tag: String,
    expected: Vec<String>,
    release_missing: bool,
    missing: Vec<String>,
    last_error: Option<String>,
    done: bool,
}

/// Waits until every `releaseManifest` row whose version is not yet in `catalog`
/// has its release and every expected zip and `.sha256` sidecar uploaded.
#[allow(clippy::too_many_arguments)]
pub fn await_releases(
    root: &str,
    catalog: &Value,
    sources: &Value,
    fetch_release: &mut dyn FnMut(&str, &str) -> Result<Option<Value>, ReleaseError>,
    timeout_secs: u64,
    interval_secs: u64,
    elapsed_secs: &mut dyn FnMut() -> u64,
    sleep: &mut dyn FnMut(u64),
    emit_line: &mut dyn FnMut(&str),
) -> Res<AwaitOutcome> {
    let mut any_ready = false;
    await_releases_with_ready(
        root,
        catalog,
        sources,
        fetch_release,
        timeout_secs,
        interval_secs,
        elapsed_secs,
        sleep,
        emit_line,
        &mut any_ready,
    )
}

#[allow(clippy::too_many_arguments)]
fn await_releases_with_ready(
    root: &str,
    catalog: &Value,
    sources: &Value,
    fetch_release: &mut dyn FnMut(&str, &str) -> Result<Option<Value>, ReleaseError>,
    timeout_secs: u64,
    interval_secs: u64,
    elapsed_secs: &mut dyn FnMut() -> u64,
    sleep: &mut dyn FnMut(u64),
    emit_line: &mut dyn FnMut(&str),
    any_ready: &mut bool,
) -> Res<AwaitOutcome> {
    let mut listed: Vec<(String, String)> = Vec::new();
    for t in catalog.at("tools")?.py_iter()? {
        listed.push((t.at("id")?.py_str(), t.at("version")?.py_str()));
    }

    let mut lines = Vec::new();
    let mut pending: Vec<PendingAwait> = Vec::new();

    for row in sources.at("sources")?.py_iter()? {
        let Some(Value::Str(manifest)) = row.field("releaseManifest") else {
            continue;
        };
        if manifest.is_empty() {
            continue;
        }
        let id = f(&row, "id");
        let version = read_release_manifest(&pypath::join(root, manifest))?;
        let current = listed
            .iter()
            .find(|(tid, _)| tid == &id)
            .map(|(_, v)| v.as_str());
        if current == Some(version.as_str()) {
            let line = format!("{} {}: already-listed", id, version);
            emit_line(&line);
            lines.push(line);
            continue;
        }
        let tag = format!("{}{}", f(&row, "tagPrefix"), version);
        let repo = f(&row, "repo");
        let expected = expected_await_assets(&row, &version);
        pending.push(PendingAwait {
            id,
            repo,
            version,
            tag,
            expected: expected.clone(),
            release_missing: true,
            missing: expected,
            last_error: None,
            done: false,
        });
    }

    if pending.is_empty() {
        return Ok(AwaitOutcome {
            lines,
            ready: false,
            timed_out: false,
        });
    }

    loop {
        for item in &mut pending {
            if item.done {
                continue;
            }
            let meta = match fetch_release(&item.repo, &item.tag) {
                Ok(m) => m,
                Err(err) => match classify_release_error(&item.repo, &item.tag, err) {
                    FetchAction::NotFound => None,
                    FetchAction::Transient(detail) => {
                        emit_line(&format!(
                            "{} {}: transient error ({}); retrying",
                            item.id, item.version, detail
                        ));
                        item.last_error = Some(detail);
                        continue;
                    }
                    FetchAction::Fatal(crash) => return Err(crash),
                },
            };
            let (release_missing, missing) = missing_release_assets(meta.as_ref(), &item.expected)?;
            if missing.is_empty() {
                item.done = true;
                *any_ready = true;
                let line = format!("{} {}: ready ({})", item.id, item.version, item.tag);
                emit_line(&line);
                lines.push(line);
            } else {
                item.release_missing = release_missing;
                item.missing = missing;
            }
        }
        if pending.iter().all(|item| item.done) {
            break;
        }
        let elapsed = elapsed_secs();
        if elapsed >= timeout_secs {
            break;
        }
        let wait = interval_secs.min(timeout_secs - elapsed);
        if wait == 0 {
            break;
        }
        sleep(wait);
    }

    let mut timed_out = false;
    for item in &pending {
        if !item.done {
            timed_out = true;
            let error_suffix = match &item.last_error {
                Some(err) => format!("; last error: {}", err),
                None => String::new(),
            };
            let line = if item.release_missing {
                format!(
                    "{} {}: timeout after {}s ({} not found; missing: {}{})",
                    item.id,
                    item.version,
                    timeout_secs,
                    item.tag,
                    item.missing.join(", "),
                    error_suffix
                )
            } else {
                format!(
                    "{} {}: timeout after {}s ({} missing: {}{})",
                    item.id,
                    item.version,
                    timeout_secs,
                    item.tag,
                    item.missing.join(", "),
                    error_suffix
                )
            };
            emit_line(&line);
            lines.push(line);
        }
    }

    Ok(AwaitOutcome {
        lines,
        ready: *any_ready,
        timed_out,
    })
}

fn write_github_output_to(path: &Path, ready: bool) -> Res<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| pyerr::os_stop(&e, path))?;
    writeln!(file, "ready={}", if ready { "true" } else { "false" })
        .map_err(|e| pyerr::os_stop(&e, path))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_await_to(
    root: &str,
    catalog: &Value,
    sources: &Value,
    fetch_release: &mut dyn FnMut(&str, &str) -> Result<Option<Value>, ReleaseError>,
    timeout_secs: u64,
    interval_secs: u64,
    elapsed_secs: &mut dyn FnMut() -> u64,
    sleep: &mut dyn FnMut(u64),
    emit_line: &mut dyn FnMut(&str),
    github_output: Option<&Path>,
) -> Res<i32> {
    let mut any_ready = false;
    let result = await_releases_with_ready(
        root,
        catalog,
        sources,
        fetch_release,
        timeout_secs,
        interval_secs,
        elapsed_secs,
        sleep,
        emit_line,
        &mut any_ready,
    );
    let ready = match &result {
        Ok(outcome) => outcome.ready,
        Err(_) => any_ready,
    };
    if let Some(path) = github_output {
        write_github_output_to(path, ready)?;
    }
    let outcome = result?;
    Ok(if outcome.timed_out { 1 } else { OK })
}

fn gh_json(args: &[String], what: &str) -> Res<Value> {
    match gh(args)? {
        None => Err(Crash::system_exit(format!("could not {}", what))),
        Some(out) => json::loads_bytes(&out),
    }
}

/// The GitHub `gh` reaches.
pub struct Gh;

impl Gh {
    fn act(&self, args: &[String], what: &str) -> Res<()> {
        let mut all = args.to_vec();
        all.push("--repo".into());
        all.push(home());
        match gh(&all)? {
            None => Err(Crash::system_exit(format!("could not {}", what))),
            Some(_) => Ok(()),
        }
    }
}

impl GitHub for Gh {
    fn tags(&self, repo: &str, prefix: &str) -> Res<Vec<String>> {
        let out = gh(&strings(&[
            "api",
            "--paginate",
            "--jq",
            ".[].ref",
            &format!("repos/{}/git/matching-refs/tags/{}", repo, prefix),
        ]))?;
        let out = match out {
            None => {
                return Err(Crash::system_exit(format!(
                    "could not list the tags of {}",
                    repo
                )))
            }
            Some(o) => pyerr::decode_utf8_py(&o, false)?,
        };
        Ok(out
            .split(crate::pystr::is_space)
            .filter(|l| l.starts_with("refs/tags/"))
            .map(|l| l["refs/tags/".len()..].to_string())
            .collect())
    }

    fn release(&self, repo: &str, tag: &str) -> Res<Option<Value>> {
        gh_release(repo, tag)
    }

    fn pull(&self, branch: &str) -> Res<Value> {
        let pulls = gh_json(
            &strings(&[
                "pr",
                "list",
                "--repo",
                &home(),
                "--head",
                branch,
                "--state",
                "all",
                "--json",
                "number,state,mergeable",
            ]),
            &format!("list the pull requests from {}", branch),
        )?;
        let mut items = pulls.py_iter()?;
        // sorted(key=number, reverse=True), stable.
        let mut err = None;
        items.sort_by(|a, b| {
            let (x, y) = match (a.at("number"), b.at("number")) {
                (Ok(x), Ok(y)) => (x.clone(), y.clone()),
                (Err(e), _) | (_, Err(e)) => {
                    err.get_or_insert(e);
                    return std::cmp::Ordering::Equal;
                }
            };
            if json::py_lt(&x, &y).unwrap_or(false) {
                std::cmp::Ordering::Greater
            } else if json::py_lt(&y, &x).unwrap_or(false) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        });
        if let Some(e) = err {
            return Err(e);
        }
        Ok(items.into_iter().next().unwrap_or(Value::Null))
    }

    fn compare(&self, head: &str, base: &str) -> Res<Value> {
        gh_json(
            &strings(&[
                "api",
                &format!("repos/{}/compare/{}...{}", home(), base, head),
            ]),
            &format!("compare {}", head),
        )
    }

    fn pull_view(&self, number: &str) -> Res<Value> {
        gh_json(
            &strings(&[
                "pr",
                "view",
                number,
                "--repo",
                &home(),
                "--json",
                "state,isDraft,headRefName,headRefOid,author,labels,body,autoMergeRequest",
            ]),
            &format!("read #{}", number),
        )
    }

    fn enable_auto(&self, number: &str, sha: &str) -> Res<()> {
        self.act(
            &strings(&[
                "pr",
                "merge",
                number,
                "--squash",
                "--auto",
                "--match-head-commit",
                sha,
            ]),
            &format!("arm auto-merge on #{}", number),
        )
    }

    fn disable_auto(&self, number: &str) -> Res<()> {
        self.act(
            &strings(&["pr", "merge", number, "--disable-auto"]),
            &format!("disarm #{}", number),
        )
    }

    fn add_label(&self, number: &str, label: &str) -> Res<()> {
        self.act(
            &strings(&["pr", "edit", number, "--add-label", label]),
            &format!("label #{}", number),
        )
    }

    fn refused_open(&self, title: &str) -> Res<bool> {
        let issues = gh_json(
            &strings(&[
                "issue",
                "list",
                "--repo",
                &home(),
                "--state",
                "open",
                "--search",
                &format!("in:title \"{}\"", title),
                "--json",
                "title",
            ]),
            "list the open issues",
        )?;
        for issue in issues.py_iter()? {
            if str_is(issue.at("title")?, title) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn comment_once(&self, number: &str, mark: &str, text: &str) -> Res<bool> {
        let pull = gh_json(
            &strings(&[
                "pr",
                "view",
                number,
                "--repo",
                &home(),
                "--json",
                "comments",
            ]),
            &format!("read #{}", number),
        )?;
        for c in pull.get_or("comments", Value::Arr(vec![]))?.py_iter()? {
            if c.get_or("body", json::s(""))?.contains_str(mark)? {
                return Ok(false);
            }
        }
        let body = format!("{}\n{}", mark, text);
        if gh(&strings(&[
            "pr",
            "comment",
            number,
            "--repo",
            &home(),
            "--body",
            &body,
        ]))?
        .is_none()
        {
            return Err(Crash::system_exit(format!(
                "could not comment on #{}",
                number
            )));
        }
        Ok(true)
    }
}

// --- What the workflow may push, close and merge ------------------------------

pub fn trailer(tool_id: &str, version: &str) -> String {
    format!("{}: {}@{}", TRAILER, tool_id, version)
}

fn splitlines(text: &str) -> Vec<String> {
    crate::pystr::splitlines_keepends(text)
        .into_iter()
        .map(|l| {
            let mut l = l;
            if l.ends_with("\r\n") {
                l.truncate(l.len() - 2);
            } else if let Some(c) = l.chars().last() {
                if matches!(
                    c as u32,
                    0x0A | 0x0B | 0x0C | 0x0D | 0x1C | 0x1D | 0x1E | 0x85 | 0x2028 | 0x2029
                ) {
                    l.truncate(l.len() - c.len_utf8());
                }
            }
            l
        })
        .collect()
}

/// `foreign(compare, tool_id, version)`.
pub fn foreign(compare: &Value, tool_id: &str, version: &str) -> Res<Vec<String>> {
    let commits = compare.get_or("commits", Value::Arr(vec![]))?.py_iter()?;
    let mine = trailer(tool_id, version);
    let mut marked = Vec::new();
    for c in &commits {
        let message = py::path(c, &["commit", "message"])?;
        let message = py::want_str(message, "splitlines")?;
        if splitlines(message).iter().any(|l| *l == mine) {
            marked.push(c.clone());
        }
    }
    if commits.len() <= 1 && marked.len() == commits.len() {
        return Ok(vec![]);
    }
    let first = marked.first();
    let mut out = Vec::new();
    for c in &commits {
        if first.map_or(false, |m| json::py_eq(m, c)) {
            continue;
        }
        let sha = c.at("sha")?.py_str();
        let short: String = sha.chars().take(12).collect();
        out.push(format!(
            "{} by {}",
            short,
            py::path(c, &["commit", "author", "name"])?.py_str()
        ));
    }
    Ok(out)
}

/// `older(pulls, tool_id, version)`.
pub fn older(pulls: &Value, tool_id: &str, version: &str) -> Res<Vec<String>> {
    let prefix = format!("catalog/bump-{}-", tool_id);
    let mine = semver_of(version);
    let mut found = Vec::new();
    for pull in pulls.py_iter()? {
        let head = pull.at("headRefName")?;
        let head = py::want_str(head, "startswith")?;
        let theirs = head.strip_prefix(prefix.as_str()).and_then(semver_of);
        if let Some(t) = theirs {
            let m = mine.clone().ok_or_else(|| {
                Crash::new(
                    "TypeError",
                    "'<' not supported between instances of 'tuple' and 'NoneType'",
                )
            })?;
            if t < m {
                found.push(pull.at("number")?.py_str());
            }
        }
    }
    Ok(found)
}

/// `arm(pull, compare, tested_sha, check)`.
pub fn arm(pull: &Value, compare: &Value, tested_sha: &str, check: &str) -> Res<String> {
    let armed = !pull.get_v("autoMergeRequest")?.is_null();
    let mut labels = Vec::new();
    for label in pull.get_or("labels", Value::Arr(vec![]))?.py_iter()? {
        let k = json::key(label.at("name")?)?;
        if !labels.contains(&k) {
            labels.push(k);
        }
    }
    let stop = |why: &str| -> String {
        if armed {
            "disarm".into()
        } else {
            format!("leave: {}", why)
        }
    };
    if !str_is(&pull.get_v("state")?, "OPEN") || pull.get_v("isDraft")?.truthy() {
        return Ok(stop("it is not an open, ready pull request"));
    }
    let head = pull.get_or("headRefName", json::s(""))?;
    let head = match &head {
        Value::Str(s) => s.clone(),
        other => {
            return Err(Crash::new(
                "TypeError",
                format!(
                    "expected string or bytes-like object, got '{}'",
                    other.type_name()
                ),
            ))
        }
    };
    let branch = match branch_re().match_(&head) {
        None => return Ok(stop("it is not a catalog/bump-<id>-<version> branch")),
        Some(m) => m,
    };
    let author = pull.get_v("author")?;
    let author = if author.truthy() {
        author
    } else {
        Value::Obj(Dict::new())
    };
    let login = author.get_v("login")?;
    if !APP_AUTHORS.iter().any(|a| str_is(&login, a)) {
        return Ok(stop("catalog-bump did not open it"));
    }
    let others = foreign(
        compare,
        &branch.name("id").unwrap(),
        &branch.name("version").unwrap(),
    )?;
    if !others.is_empty() {
        return Ok(format!(
            "hold: its branch holds commits catalog-bump did not write: {}",
            others.join(", ")
        ));
    }
    let files = match compare.field("files") {
        None => {
            if compare.as_dict().is_none() {
                compare.contains_str("files")?;
            }
            return Ok("hold: GitHub did not say which files the branch changes".into());
        }
        Some(f) => f.clone(),
    };
    let file_list = files.py_iter()?;
    let mut outside = Vec::new();
    for fl in &file_list {
        let name = fl.get_v("filename")?;
        if !BUMP_FILES.iter().any(|b| str_is(&name, b)) {
            outside.push(fl.get_or("filename", json::s("?"))?);
        }
    }
    let outside = json::py_sorted(&outside)?;
    if !outside.is_empty() || file_list.len() >= 300 {
        let listed: Vec<String> = outside
            .iter()
            .take(20)
            .map(|f| format!("`{}`", f.py_str()))
            .collect();
        let listed = if listed.is_empty() {
            "300 files or more".to_string()
        } else {
            listed.join(", ")
        };
        return Ok(format!(
            "hold: a bump changes only {}; this branch also changes {}",
            BUMP_FILES
                .iter()
                .map(|f| format!("`{}`", f))
                .collect::<Vec<_>>()
                .join(" and "),
            listed
        ));
    }
    if check == "pushed" {
        return Ok("leave: catalog-bump's own commit; catalog-check decides".into());
    }
    if check != "success" {
        return Ok(stop(&format!("catalog-check ended {}", check)));
    }
    if !str_is(&pull.get_v("headRefOid")?, tested_sha) {
        return Ok("leave: the branch moved since catalog-check ran; that run decides".into());
    }
    let mut held: Vec<String> = HOLDS
        .iter()
        .filter(|h| labels.contains(&json::Key::Str(h.to_string())))
        .map(|h| h.to_string())
        .collect();
    held.sort();
    if !held.is_empty() {
        return Ok(stop(&format!("it is held: {}", held.join(", "))));
    }
    let body = pull.get_v("body")?;
    let body = if body.truthy() { body } else { json::s("") };
    if !body.contains_str(AUTOMERGE_MARK)? {
        return Ok(stop(
            "catalog-bump did not mark it as one that may merge itself",
        ));
    }
    if armed {
        return Ok("leave: auto-merge is already on".into());
    }
    Ok("arm".into())
}

/// `automerge(github, number, tested_sha, check, base)`.
pub fn automerge(
    github: &dyn GitHub,
    number: &str,
    tested_sha: &str,
    check: &str,
    base: &str,
) -> Res<String> {
    let pull = github.pull_view(number)?;
    let head = pull.get_or("headRefOid", json::s(""))?.py_str();
    let compare = github.compare(&head, base)?;
    let decision = arm(&pull, &compare, tested_sha, check)?;
    if decision == "arm" {
        github.enable_auto(number, tested_sha)?;
    } else if decision == "disarm" {
        github.disable_auto(number)?;
    } else if let Some(why) = decision.strip_prefix("hold: ") {
        if !pull.get_v("autoMergeRequest")?.is_null() {
            github.disable_auto(number)?;
        }
        github.add_label(number, "needs-human")?;
        github.comment_once(
            number,
            HELD_MARK,
            &format!(
                "This pull request will not merge itself: {}. Auto-merge is off and it is labelled needs-human; a person decides.",
                why
            ),
        )?;
    }
    Ok(decision)
}

// --- The command --------------------------------------------------------------

/// `workspace(given)`.
pub fn workspace(given: Option<&str>) -> String {
    if let Some(g) = given.filter(|g| !g.is_empty()) {
        return pypath::norm(g);
    }
    if let Ok(w) = std::env::var("BUILD_WORKSPACE_DIRECTORY") {
        if !w.is_empty() {
            return pypath::norm(&w);
        }
    }
    let here: PathBuf = crate::here::catalog_dir();
    here.parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".into())
}

/// `refusal(sources, tool_id, tag, reasons)`.
pub fn refusal(sources: &Value, tool_id: &str, tag: &str, reasons: &[String]) -> Res<Value> {
    let version = match row_for(sources, tool_id) {
        Ok(row) => version_of(&row, tag).unwrap_or_else(|| tag.to_string()),
        Err(Stop::Crash(c)) => return Err(c),
        Err(_) => tag.to_string(),
    };
    let mut lines = vec![
        format!(
            "catalog-bump refused to list `{}` from the release `{}`:",
            tool_id, tag
        ),
        String::new(),
    ];
    lines.extend(reasons.iter().map(|r| format!("- {}", r)));
    lines.push(String::new());
    lines.push("While this issue is open, the hourly run skips this version, and no pull request is opened for it. Close the issue to let it try again (for example once the release's files are fixed).".into());
    Ok(json::dict(vec![
        ("status", json::s("refused")),
        ("id", json::s(tool_id)),
        ("tag", json::s(tag)),
        ("version", json::s(&version)),
        ("message", json::s(reasons.join("; "))),
        ("reasons", Value::Arr(reasons.iter().map(json::s).collect())),
        ("issue_title", json::s(refused_title(tool_id, &version))),
        ("issue_body", json::s(lines.join("\n") + "\n")),
    ]))
}

fn val(s: &'static str, dest: &'static str, required: bool, help: Option<&str>) -> Opt {
    Opt {
        strings: vec![s],
        dest,
        kind: Kind::Value,
        help: help.map(String::from),
        required,
    }
}

fn subparser(command: &str) -> Parser {
    let opts = match command {
        "bump" => vec![
            val(
                "--id",
                "id",
                true,
                Some("the catalog entry, e.g. dev.vitruvian.speaker"),
            ),
            val(
                "--tag",
                "tag",
                true,
                Some("the release, e.g. vitruvian-speaker-v1.20.0"),
            ),
            val(
                "--release-dir",
                "release_dir",
                false,
                Some("read the release from this folder, not GitHub"),
            ),
            val(
                "--result-out",
                "result_out",
                false,
                Some("write what the pull request needs here, as JSON"),
            ),
            val(
                "--now",
                "now",
                false,
                Some("the time to set generated to (tests)"),
            ),
            val(
                "--root",
                "root",
                false,
                Some("the repository (default: where bazel run started)"),
            ),
        ],
        "plan" => vec![
            val("--out", "out", false, Some("write the list here, as JSON")),
            val(
                "--root",
                "root",
                false,
                Some("the repository (default: this file's)"),
            ),
        ],
        "await" => vec![
            val(
                "--timeout",
                "timeout",
                false,
                Some("seconds to wait before failing (default: 3600)"),
            ),
            val(
                "--interval",
                "interval",
                false,
                Some("seconds between polls (default: 60)"),
            ),
            val(
                "--root",
                "root",
                false,
                Some("the repository (default: this file's)"),
            ),
        ],
        "foreign" => vec![
            val(
                "--compare",
                "compare",
                true,
                Some("GitHub's compare, as JSON"),
            ),
            val("--id", "id", true, None),
            val("--version", "version", true, None),
        ],
        "arm" => vec![
            val(
                "--pull",
                "pull",
                true,
                Some("gh pr view --json ..., as JSON"),
            ),
            val(
                "--compare",
                "compare",
                true,
                Some("compare main...head, as JSON"),
            ),
            val("--tested-sha", "tested_sha", true, None),
            val(
                "--check",
                "check",
                true,
                Some("catalog-check's result, or pushed"),
            ),
        ],
        "automerge" => vec![
            val("--pr", "pr", true, None),
            val("--tested-sha", "tested_sha", true, None),
            val(
                "--check",
                "check",
                true,
                Some("catalog-check's result, or pushed"),
            ),
            val("--base", "base", false, None),
        ],
        _ => vec![
            val(
                "--pulls",
                "pulls",
                true,
                Some("gh pr list --json number,headRefName"),
            ),
            val("--id", "id", true, None),
            val("--version", "version", true, None),
        ],
    };
    let mut all = vec![Opt::help()];
    all.extend(opts);
    Parser {
        prog: format!("bump.py {}", command),
        description: None,
        opts: all,
    }
}

const COMMANDS: [&str; 7] = [
    "bump",
    "plan",
    "await",
    "foreign",
    "older",
    "arm",
    "automerge",
];

fn main_parser() -> Parser {
    Parser {
        prog: "bump.py".into(),
        description: None,
        opts: vec![Opt::help()],
    }
}

/// `main(argv)`.
pub fn main(argv: &[String]) -> i32 {
    let mut argv = argv.to_vec();
    if argv.is_empty() || !COMMANDS.contains(&argv[0].as_str()) {
        argv.insert(0, "bump".into());
    }
    let command = argv[0].clone();
    let p = subparser(&command);
    let int = |dest: &str, v: &str| {
        if matches!(dest, "pr" | "timeout" | "interval") {
            crate::argparse::py_int(v).map(|_| ()).ok_or("int")
        } else {
            Ok(())
        }
    };
    let values = match p.parse_known(&argv[1..], &int) {
        Ok((v, extras)) => {
            if !extras.is_empty() {
                let mut e = main_parser().unrecognized(&extras);
                e.stderr = e.stderr.replacen(
                    "usage: bump.py [-h]\n",
                    "usage: bump.py [-h] {bump,plan,await,foreign,arm,automerge,older} ...\n",
                    1,
                );
                eprint!("{}", e.stderr);
                return e.code;
            }
            v
        }
        Err(exit) => {
            print!("{}", exit.stdout);
            eprint!("{}", exit.stderr);
            return exit.code;
        }
    };
    match run(&command, &values) {
        Ok(code) => code,
        Err(c) => pyerr::finish(&c),
    }
}

fn read_json_arg(path: &str) -> Res<Value> {
    json::loads(&pyerr::read_text(&pypath::norm(path))?)
}

fn run(command: &str, args: &crate::argparse::Values) -> Res<i32> {
    let v = |k: &str| args.value(k).map(String::from);
    match command {
        "foreign" => {
            let compare = read_json_arg(&v("compare").unwrap())?;
            for line in foreign(&compare, &v("id").unwrap(), &v("version").unwrap())? {
                println!("{}", line);
            }
            return Ok(OK);
        }
        "arm" => {
            let pull = read_json_arg(&v("pull").unwrap())?;
            let compare = read_json_arg(&v("compare").unwrap())?;
            println!(
                "{}",
                arm(
                    &pull,
                    &compare,
                    &v("tested_sha").unwrap(),
                    &v("check").unwrap()
                )?
            );
            return Ok(OK);
        }
        "automerge" => {
            let pr = crate::argparse::py_int(&v("pr").unwrap())
                .unwrap_or(0)
                .to_string();
            let base = v("base").unwrap_or_else(|| "main".into());
            let decision = automerge(
                &Gh,
                &pr,
                &v("tested_sha").unwrap(),
                &v("check").unwrap(),
                &base,
            )?;
            println!("#{}: {}", pr, decision);
            return Ok(OK);
        }
        "older" => {
            let pulls = read_json_arg(&v("pulls").unwrap())?;
            for n in older(&pulls, &v("id").unwrap(), &v("version").unwrap())? {
                println!("{}", n);
            }
            return Ok(OK);
        }
        _ => {}
    }
    let root = workspace(args.value("root"));
    let sources = load_sources(&pypath::join(&root, SOURCES))?;
    if command == "plan" {
        let (_, catalog) = rules::load(Path::new(&pypath::join(&root, CATALOG)))?;
        let found = plan(&catalog, &sources, &Gh, &|s| {
            std::thread::sleep(std::time::Duration::from_secs(s))
        })?;
        let text = json::dumps_plain(&Value::Arr(found));
        if let Some(out) = v("out").filter(|o| !o.is_empty()) {
            pyerr::write_bytes(&pypath::norm(&out), (text.clone() + "\n").as_bytes())?;
        }
        println!("{}", text);
        return Ok(OK);
    }
    if command == "await" {
        let timeout = match v("timeout").filter(|s| !s.is_empty()) {
            Some(s) => {
                let n = crate::argparse::py_int(&s)
                    .ok_or_else(|| Crash::system_exit(format!("invalid --timeout: {}", s)))?;
                if n < 0 {
                    return Err(Crash::system_exit(format!(
                        "--timeout must be non-negative, got {}",
                        n
                    )));
                }
                n as u64
            }
            None => DEFAULT_AWAIT_TIMEOUT,
        };
        let interval = match v("interval").filter(|s| !s.is_empty()) {
            Some(s) => {
                let n = crate::argparse::py_int(&s)
                    .ok_or_else(|| Crash::system_exit(format!("invalid --interval: {}", s)))?;
                if n <= 0 {
                    return Err(Crash::system_exit(format!(
                        "--interval must be positive, got {}",
                        n
                    )));
                }
                n as u64
            }
            None => DEFAULT_AWAIT_INTERVAL,
        };
        let (_, catalog) = rules::load(Path::new(&pypath::join(&root, CATALOG)))?;
        let start = std::time::Instant::now();
        let output_path = std::env::var_os("GITHUB_OUTPUT")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        return run_await_to(
            &root,
            &catalog,
            &sources,
            &mut gh_release_fetch,
            timeout,
            interval,
            &mut || start.elapsed().as_secs(),
            &mut |s| std::thread::sleep(std::time::Duration::from_secs(s)),
            &mut |line| println!("{}", line),
            output_path.as_deref(),
        );
    }
    let id = v("id").unwrap();
    let tag = v("tag").unwrap();
    let release: Box<dyn Release> = match v("release_dir").filter(|d| !d.is_empty()) {
        Some(d) => Box::new(FolderRelease {
            folder: pypath::norm(&d),
        }),
        None => {
            let row = match row_for(&sources, &id) {
                Ok(r) => r,
                Err(Stop::Refused(r)) => return Err(Crash::system_exit(r.join("; "))),
                Err(Stop::Crash(c)) => return Err(c),
                Err(_) => unreachable!(),
            };
            Box::new(GhRelease {
                repo: f(&row, "repo"),
                tag: tag.clone(),
            })
        }
    };
    let now = match v("now").filter(|n| !n.is_empty()) {
        Some(n) => timefmt::parse(&n).ok_or_else(|| {
            Crash::new(
                "ValueError",
                format!(
                    "time data {} does not match format '%Y-%m-%dT%H:%M:%SZ'",
                    crate::pystr::repr_str(&n)
                ),
            )
        })?,
        None => timefmt::now(),
    };
    let (result, status) = match bump(&root, &sources, &id, &tag, release.as_ref(), now) {
        Ok(r) => (r, OK),
        Err(Stop::NotReady(why)) => {
            notice(&format!("{} {}: skipped, {}.", id, tag, why));
            (
                json::dict(vec![
                    ("status", json::s("not-ready")),
                    ("message", json::s(why)),
                ]),
                NOT_READY,
            )
        }
        Err(Stop::Unavailable(why)) => {
            eprintln!("NOT OK   {} {}: {}; try again later.", id, tag, why);
            (
                json::dict(vec![
                    ("status", json::s("unavailable")),
                    ("message", json::s(why)),
                ]),
                UNAVAILABLE,
            )
        }
        Err(Stop::NotListed(why)) => {
            notice(&format!("{}: skipped, {}.", id, why));
            (
                json::dict(vec![
                    ("status", json::s("not-listed")),
                    ("message", json::s(why)),
                ]),
                NOT_LISTED,
            )
        }
        Err(Stop::Refused(reasons)) => {
            for reason in &reasons {
                eprintln!("NOT OK   {} {}: {}", id, tag, reason);
            }
            eprintln!("Nothing was written.");
            (refusal(&sources, &id, &tag, &reasons)?, REFUSED)
        }
        Err(Stop::Crash(c)) => return Err(c),
    };
    if result
        .field("status")
        .map_or(false, |s| str_is(s, "current"))
    {
        println!("{}: the catalog already lists {}. Nothing to do.", id, tag);
    }
    if let Some(out) = v("result_out").filter(|o| !o.is_empty()) {
        pyerr::write_bytes(
            &pypath::norm(&out),
            (json::dumps(&result, Some(2), false) + "\n").as_bytes(),
        )?;
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_and_tag_helpers() {
        assert_eq!(
            branch_for("dev.vitruvian.speaker", "1.20.0"),
            "catalog/bump-dev.vitruvian.speaker-1.20.0"
        );
        let row = json::loads(r#"{"tagPrefix": "vitruvian-speaker-v"}"#).unwrap();
        assert_eq!(
            version_of(&row, "vitruvian-speaker-v1.20.0"),
            Some("1.20.0".to_string())
        );
        assert_eq!(version_of(&row, "v1.20.0"), None);
    }

    #[test]
    fn dumps_depth_cap_on_2mb_thread() {
        let handle = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let d = json::MAX_DEPTH;
                for (open, close) in [("[", "]"), ("{\"a\":", "}")] {
                    let doc = format!("{}1{}", open.repeat(d), close.repeat(d));
                    let v = json::loads(&doc).unwrap();
                    let rendered = dumps(&v, 0);
                    let reparsed = json::loads(&rendered).unwrap();
                    assert!(json::py_eq(&v, &reparsed));

                    let over = format!("{}1{}", open.repeat(d + 1), close.repeat(d + 1));
                    let err = json::loads(&over).unwrap_err();
                    assert_eq!(err.class, "RecursionError");
                }
            })
            .unwrap();
        handle.join().unwrap();
    }

    const ARM64_CPU: i32 = 0x0100000C;
    const X86_64_CPU: i32 = 0x01000007;

    fn thin_macho(cputype: i32) -> Vec<u8> {
        let raw = (14u32 << 16) | (0u32 << 8);
        let mut cmd = Vec::new();
        let put = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
        for x in [0x32, 24, 1, raw, raw, 0] {
            put(&mut cmd, x);
        }
        let mut out = Vec::new();
        for x in [0xFEEDFACF, cputype as u32, 0, 2, 1, cmd.len() as u32, 0, 0] {
            put(&mut out, x);
        }
        out.extend(cmd);
        out.extend([0u8; 64]);
        out
    }

    fn fat_macho(slices: &[(i32, Vec<u8>)]) -> Vec<u8> {
        let offset = 4096u32;
        let mut arches = Vec::new();
        let mut body: Vec<u8> = Vec::new();
        for (cpu, data) in slices {
            for x in [
                *cpu as u32,
                0,
                offset + body.len() as u32,
                data.len() as u32,
                12,
            ] {
                arches.extend_from_slice(&x.to_be_bytes());
            }
            body.extend(data);
        }
        let mut head = Vec::new();
        head.extend_from_slice(&0xCAFEBABEu32.to_be_bytes());
        head.extend_from_slice(&(slices.len() as u32).to_be_bytes());
        head.extend(arches);
        head.resize(offset as usize, 0);
        head.extend(body);
        head
    }

    fn make_tool_zip(version: &str, bin_bytes: &[u8]) -> Vec<u8> {
        let manifest = format!(
            r#"{{
                "id": "dev.vitruvian.code",
                "name": {{"en": "Vitruvian Code"}},
                "publisher": "VitruvianSoftware",
                "description": {{"en": "Runs Antigravity."}},
                "version": "{}",
                "protocol": "2",
                "uses": ["notify"],
                "runtime": {{"exec": "bin/tool"}},
                "contributes": {{"commands": [{{"id": "quickPrompt", "title": {{"en": "Open Quick Prompt"}}}}]}}
            }}"#,
            version
        );
        let mut z = crate::zip::ZipWriter::new(true);
        z.writestr(
            "vitruvian-tool.json",
            manifest.as_bytes(),
            3,
            0o100644 << 16,
        );
        z.writestr("bin/tool", bin_bytes, 3, 0o100755 << 16);
        z.finish()
    }

    fn setup_bump_workspace(initial_entry_extra: &str) -> (TempDir, Value) {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("catalog")).unwrap();
        std::fs::create_dir_all(root.join("apps/desktop/vitruvian-atrium/Resources")).unwrap();
        let schema_src = crate::here::catalog_dir().join("catalog.schema.json");
        std::fs::copy(schema_src, root.join(SCHEMA)).unwrap();
        std::fs::write(root.join("catalog/public-key.txt"), "KEY=\n").unwrap();
        std::fs::write(
            root.join(APP_INFO),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>LSMinimumSystemVersion</key><string>14.0</string></dict></plist>"#,
        )
        .unwrap();
        let catalog_json = format!(
            r#"{{
  "version": 1,
  "generated": "2026-11-26T00:00:00Z",
  "tools": [
    {{
      "id": "dev.vitruvian.code",
      "name": {{"en": "Vitruvian Code"}},
      "publisher": "VitruvianSoftware",
      "summary": {{"en": "Runs Antigravity."}},
      "version": "1.50.0",
      "protocol": "2",
      "minimumAppVersion": "3.72.1",
      "source": "https://github.com/VitruvianSoftware/vitruvian-code",
      "download": {{
        "url": "https://github.com/VitruvianSoftware/vitruvian-code/releases/download/v1.50.0/vitruvian-code-tool-1.50.0.zip",
        "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
        "size": 100
      }}{},
      "uses": ["notify"],
      "commands": [{{"id": "quickPrompt", "title": {{"en": "Open Quick Prompt"}}}}]
    }}
  ]
}}"#,
            initial_entry_extra
        );
        std::fs::write(root.join(CATALOG), catalog_json).unwrap();
        let sources = json::loads(
            r#"{
                "sources": [{
                    "id": "dev.vitruvian.code",
                    "repo": "VitruvianSoftware/vitruvian-code",
                    "tagPrefix": "v",
                    "asset": "vitruvian-code-tool-{version}.zip",
                    "architectures": {
                        "arm64": "vitruvian-code-tool-{version}-arm64.zip",
                        "x86_64": "vitruvian-code-tool-{version}-x86_64.zip"
                    },
                    "uploader": "ipv1337",
                    "universal": true
                }]
            }"#,
        )
        .unwrap();
        (dir, sources)
    }

    fn write_release_asset(
        rel_dir: &Path,
        name: &str,
        bytes: &[u8],
        with_sidecar: bool,
    ) -> Vec<Value> {
        let sha = sha256::hexdigest(bytes);
        std::fs::write(rel_dir.join(name), bytes).unwrap();
        let mut assets = vec![json::dict(vec![
            ("name", json::s(name)),
            ("size", json::int(bytes.len() as i128)),
            ("digest", json::s(format!("sha256:{}", sha))),
            ("uploader", json::dict(vec![("login", json::s("ipv1337"))])),
        ])];
        if with_sidecar {
            let side_name = format!("{}.sha256", name);
            let side_bytes = format!("{}  {}\n", sha, name);
            std::fs::write(rel_dir.join(&side_name), side_bytes.as_bytes()).unwrap();
            assets.push(json::dict(vec![
                ("name", json::s(&side_name)),
                ("size", json::int(side_bytes.len() as i128)),
                ("uploader", json::dict(vec![("login", json::s("ipv1337"))])),
            ]));
        }
        assets
    }

    #[test]
    fn load_sources_validates_architectures() {
        let real = crate::here::catalog_dir().join("sources.json");
        assert!(load_sources(&real.to_string_lossy()).is_ok());

        let tmp = TempDir::new().unwrap();
        for bad in [
            r#"{"sources":[{"id":"a.b","repo":"x/y","tagPrefix":"v","asset":"a-{version}.zip","uploader":"u","architectures":{}}]}"#,
            r#"{"sources":[{"id":"a.b","repo":"x/y","tagPrefix":"v","asset":"a-{version}.zip","uploader":"u","architectures":{"universal":"a-{version}.zip"}}]}"#,
            r#"{"sources":[{"id":"a.b","repo":"x/y","tagPrefix":"v","asset":"a-{version}.zip","uploader":"u","architectures":{"arm64":"a-arm64.zip"}}]}"#,
            r#"{"sources":[{"id":"a.b","repo":"x/y","tagPrefix":"v","asset":"a-{version}.zip","uploader":"u","architectures":["arm64"]}]}"#,
        ] {
            let p = tmp.path().join("sources.json");
            std::fs::write(&p, bad).unwrap();
            assert!(load_sources(&p.to_string_lossy()).is_err(), "{}", bad);
        }
    }

    #[test]
    fn bump_writes_downloads_when_both_per_arch_assets_pass() {
        let (ws, sources) = setup_bump_workspace("");
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        let arm_zip = make_tool_zip("1.52.0", &thin_macho(ARM64_CPU));
        let x86_zip = make_tool_zip("1.52.0", &thin_macho(X86_64_CPU));
        let mut assets = Vec::new();
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0.zip",
            &main_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-arm64.zip",
            &arm_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-x86_64.zip",
            &x86_zip,
            true,
        ));
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let res = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap();
        assert_eq!(res.at("status").unwrap().py_str(), "bumped");
        let body = res.at("body").unwrap().py_str();
        assert!(body.contains("- **Per-architecture downloads:**"));
        assert!(body.contains("any present per-architecture zips by the same checks"));

        let (_, written) = rules::load(&ws.path().join(CATALOG)).unwrap();
        let entry = &written.at("tools").unwrap().as_list().unwrap()[0];
        let dls = entry.at("downloads").unwrap();
        assert_eq!(
            dls.at("arm64").unwrap().at("sha256").unwrap().py_str(),
            sha256::hexdigest(&arm_zip)
        );
        assert_eq!(
            dls.at("x86_64").unwrap().at("sha256").unwrap().py_str(),
            sha256::hexdigest(&x86_zip)
        );
    }

    #[test]
    fn bump_removes_stale_downloads_when_per_arch_asset_missing() {
        let stale = r#",
      "downloads": {
        "arm64": {
          "url": "https://github.com/VitruvianSoftware/vitruvian-code/releases/download/v1.50.0/vitruvian-code-tool-1.50.0-arm64.zip",
          "sha256": "1111111111111111111111111111111111111111111111111111111111111111",
          "size": 100
        }
      }"#;
        let (ws, sources) = setup_bump_workspace(stale);
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        let arm_zip = make_tool_zip("1.52.0", &thin_macho(ARM64_CPU));
        let mut assets = Vec::new();
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0.zip",
            &main_zip,
            true,
        ));
        // Only arm64 present, x86_64 missing -> must remove stale downloads.
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-arm64.zip",
            &arm_zip,
            true,
        ));
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let res = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap();
        assert_eq!(res.at("status").unwrap().py_str(), "bumped");
        let (_, written) = rules::load(&ws.path().join(CATALOG)).unwrap();
        let entry = &written.at("tools").unwrap().as_list().unwrap()[0];
        assert!(entry.field("downloads").is_none());

        // Also verify a row with no `architectures` removes stale downloads.
        let (ws2, mut sources_no_arch) = setup_bump_workspace(stale);
        if let Some(Value::Arr(rows)) = sources_no_arch.field_mut("sources") {
            if let Some(Value::Obj(r)) = rows.get_mut(0) {
                r.retain(|(k, _)| k != "architectures");
            }
        }
        let rel_dir2 = ws2.path().join("release");
        std::fs::create_dir_all(&rel_dir2).unwrap();
        let main_only =
            write_release_asset(&rel_dir2, "vitruvian-code-tool-1.52.0.zip", &main_zip, true);
        let meta2 = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(main_only)),
        ]);
        std::fs::write(rel_dir2.join("release.json"), dumps(&meta2, 0)).unwrap();
        let rel2 = FolderRelease {
            folder: rel_dir2.to_string_lossy().into_owned(),
        };
        bump(
            &ws2.path().to_string_lossy(),
            &sources_no_arch,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel2,
            1_795_800_000,
        )
        .unwrap();
        let (_, written2) = rules::load(&ws2.path().join(CATALOG)).unwrap();
        assert!(written2.at("tools").unwrap().as_list().unwrap()[0]
            .field("downloads")
            .is_none());
    }

    #[test]
    fn bump_refuses_per_arch_zip_missing_its_architecture() {
        let (ws, sources) = setup_bump_workspace("");
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        // arm64 zip wrongly contains an x86_64-only Mach-O.
        let wrong_arm_zip = make_tool_zip("1.52.0", &thin_macho(X86_64_CPU));
        let x86_zip = make_tool_zip("1.52.0", &thin_macho(X86_64_CPU));
        let mut assets = Vec::new();
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0.zip",
            &main_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-arm64.zip",
            &wrong_arm_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-x86_64.zip",
            &x86_zip,
            true,
        ));
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let err = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap_err();
        match err {
            Stop::Refused(reasons) => {
                assert!(
                    reasons.iter().any(|r| r.contains("arm64")),
                    "expected arm64 refusal, got {:?}",
                    reasons
                );
            }
            other => panic!("expected Stop::Refused, got {:?}", other),
        }
    }

    #[test]
    fn bump_refuses_missing_per_arch_sidecar() {
        let (ws, sources) = setup_bump_workspace("");
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        let arm_zip = make_tool_zip("1.52.0", &thin_macho(ARM64_CPU));
        let mut assets = Vec::new();
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0.zip",
            &main_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-arm64.zip",
            &arm_zip,
            false,
        ));
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let err = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap_err();
        match err {
            Stop::Refused(reasons) => {
                assert!(
                    reasons.iter().any(|r| r.contains(".sha256")),
                    "expected .sha256 refusal, got {:?}",
                    reasons
                );
            }
            other => panic!("expected Stop::Refused, got {:?}", other),
        }
    }

    #[test]
    fn bump_refuses_per_arch_wrong_uploader() {
        let (ws, sources) = setup_bump_workspace("");
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        let arm_zip = make_tool_zip("1.52.0", &thin_macho(ARM64_CPU));
        let x86_zip = make_tool_zip("1.52.0", &thin_macho(X86_64_CPU));
        let mut assets = Vec::new();
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0.zip",
            &main_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-arm64.zip",
            &arm_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-x86_64.zip",
            &x86_zip,
            true,
        ));
        for asset in &mut assets {
            if asset.field("name") == Some(&json::s("vitruvian-code-tool-1.52.0-arm64.zip")) {
                if let Value::Obj(d) = asset {
                    d.dict_insert("uploader", json::dict(vec![("login", json::s("intruder"))]));
                }
            }
        }
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let err = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap_err();
        match err {
            Stop::Refused(reasons) => {
                assert!(
                    reasons.iter().any(|r| {
                        r.contains("vitruvian-code-tool-1.52.0-arm64.zip") && r.contains("intruder")
                    }),
                    "expected wrong uploader refusal, got {:?}",
                    reasons
                );
            }
            other => panic!("expected Stop::Refused, got {:?}", other),
        }
        let (_, written) = rules::load(&ws.path().join(CATALOG)).unwrap();
        assert_eq!(
            written.at("tools").unwrap().as_list().unwrap()[0]
                .at("version")
                .unwrap()
                .py_str(),
            "1.50.0"
        );
    }

    #[test]
    fn bump_refuses_per_arch_sidecar_sha_mismatch() {
        let (ws, sources) = setup_bump_workspace("");
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        let arm_zip = make_tool_zip("1.52.0", &thin_macho(ARM64_CPU));
        let x86_zip = make_tool_zip("1.52.0", &thin_macho(X86_64_CPU));
        let mut assets = Vec::new();
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0.zip",
            &main_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-arm64.zip",
            &arm_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-x86_64.zip",
            &x86_zip,
            true,
        ));
        let bad_sidecar = format!("{}  vitruvian-code-tool-1.52.0-arm64.zip\n", "0".repeat(64));
        std::fs::write(
            rel_dir.join("vitruvian-code-tool-1.52.0-arm64.zip.sha256"),
            bad_sidecar.as_bytes(),
        )
        .unwrap();
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let err = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap_err();
        match err {
            Stop::Refused(reasons) => {
                assert!(
                    reasons
                        .iter()
                        .any(|r| r.contains("vitruvian-code-tool-1.52.0-arm64.zip.sha256 says")),
                    "expected sidecar sha mismatch refusal, got {:?}",
                    reasons
                );
            }
            other => panic!("expected Stop::Refused, got {:?}", other),
        }
        let (_, written) = rules::load(&ws.path().join(CATALOG)).unwrap();
        assert_eq!(
            written.at("tools").unwrap().as_list().unwrap()[0]
                .at("version")
                .unwrap()
                .py_str(),
            "1.50.0"
        );
    }

    #[test]
    fn bump_refuses_per_arch_sidecar_wrong_filename() {
        let (ws, sources) = setup_bump_workspace("");
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        let arm_zip = make_tool_zip("1.52.0", &thin_macho(ARM64_CPU));
        let x86_zip = make_tool_zip("1.52.0", &thin_macho(X86_64_CPU));
        let mut assets = Vec::new();
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0.zip",
            &main_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-arm64.zip",
            &arm_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-x86_64.zip",
            &x86_zip,
            true,
        ));
        let bad_sidecar = format!("{}  wrong-name.zip\n", sha256::hexdigest(&arm_zip));
        std::fs::write(
            rel_dir.join("vitruvian-code-tool-1.52.0-arm64.zip.sha256"),
            bad_sidecar.as_bytes(),
        )
        .unwrap();
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let err = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap_err();
        match err {
            Stop::Refused(reasons) => {
                assert!(
                    reasons
                        .iter()
                        .any(|r| r.contains("is the checksum of wrong-name.zip")),
                    "expected sidecar wrong filename refusal, got {:?}",
                    reasons
                );
            }
            other => panic!("expected Stop::Refused, got {:?}", other),
        }
        let (_, written) = rules::load(&ws.path().join(CATALOG)).unwrap();
        assert_eq!(
            written.at("tools").unwrap().as_list().unwrap()[0]
                .at("version")
                .unwrap()
                .py_str(),
            "1.50.0"
        );
    }

    #[test]
    fn bump_refuses_per_arch_github_digest_mismatch() {
        let (ws, sources) = setup_bump_workspace("");
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        let arm_zip = make_tool_zip("1.52.0", &thin_macho(ARM64_CPU));
        let x86_zip = make_tool_zip("1.52.0", &thin_macho(X86_64_CPU));
        let mut assets = Vec::new();
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0.zip",
            &main_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-arm64.zip",
            &arm_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-x86_64.zip",
            &x86_zip,
            true,
        ));
        for asset in &mut assets {
            if asset.field("name") == Some(&json::s("vitruvian-code-tool-1.52.0-arm64.zip")) {
                if let Value::Obj(d) = asset {
                    d.dict_insert("digest", json::s(&format!("sha256:{}", "f".repeat(64))));
                }
            }
        }
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let err = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap_err();
        match err {
            Stop::Refused(reasons) => {
                assert!(
                    reasons.iter().any(|r| {
                        r.contains("vitruvian-code-tool-1.52.0-arm64.zip's SHA-256 is")
                            && r.contains("GitHub says")
                    }),
                    "expected GitHub digest mismatch refusal, got {:?}",
                    reasons
                );
            }
            other => panic!("expected Stop::Refused, got {:?}", other),
        }
        let (_, written) = rules::load(&ws.path().join(CATALOG)).unwrap();
        assert_eq!(
            written.at("tools").unwrap().as_list().unwrap()[0]
                .at("version")
                .unwrap()
                .py_str(),
            "1.50.0"
        );
    }

    #[test]
    fn bump_removes_downloads_when_all_per_arch_assets_absent() {
        let stale = r#",
      "downloads": {
        "arm64": {
          "url": "https://github.com/VitruvianSoftware/vitruvian-code/releases/download/v1.50.0/vitruvian-code-tool-1.50.0-arm64.zip",
          "sha256": "1111111111111111111111111111111111111111111111111111111111111111",
          "size": 100
        }
      }"#;
        let (ws, sources) = setup_bump_workspace(stale);
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        let assets =
            write_release_asset(&rel_dir, "vitruvian-code-tool-1.52.0.zip", &main_zip, true);
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let res = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap();
        assert_eq!(res.at("status").unwrap().py_str(), "bumped");
        let (_, written) = rules::load(&ws.path().join(CATALOG)).unwrap();
        let entry = &written.at("tools").unwrap().as_list().unwrap()[0];
        assert_eq!(entry.at("version").unwrap().py_str(), "1.52.0");
        assert!(entry.field("downloads").is_none());
    }

    #[test]
    fn bump_refuses_missing_per_arch_sidecar_before_fetch() {
        let (ws, sources) = setup_bump_workspace("");
        let rel_dir = ws.path().join("release");
        std::fs::create_dir_all(&rel_dir).unwrap();
        let universal = fat_macho(&[
            (X86_64_CPU, thin_macho(X86_64_CPU)),
            (ARM64_CPU, thin_macho(ARM64_CPU)),
        ]);
        let main_zip = make_tool_zip("1.52.0", &universal);
        let arm_zip = make_tool_zip("1.52.0", &thin_macho(ARM64_CPU));
        let x86_zip = make_tool_zip("1.52.0", &thin_macho(X86_64_CPU));
        let mut assets = Vec::new();
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0.zip",
            &main_zip,
            true,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-arm64.zip",
            &arm_zip,
            false,
        ));
        assets.extend(write_release_asset(
            &rel_dir,
            "vitruvian-code-tool-1.52.0-x86_64.zip",
            &x86_zip,
            true,
        ));
        let release_meta = json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ]);
        std::fs::write(rel_dir.join("release.json"), dumps(&release_meta, 0)).unwrap();
        // Remove the arm64 zip from disk so passing bump.rs:540 would fail with Unavailable instead of Refused.
        std::fs::remove_file(rel_dir.join("vitruvian-code-tool-1.52.0-arm64.zip")).unwrap();

        let rel = FolderRelease {
            folder: rel_dir.to_string_lossy().into_owned(),
        };
        let err = bump(
            &ws.path().to_string_lossy(),
            &sources,
            "dev.vitruvian.code",
            "v1.52.0",
            &rel,
            1_795_800_000,
        )
        .unwrap_err();
        match err {
            Stop::Refused(reasons) => {
                assert!(
                    reasons.iter().any(|r| r.contains(
                        "v1.52.0 has vitruvian-code-tool-1.52.0-arm64.zip but no vitruvian-code-tool-1.52.0-arm64.zip.sha256"
                    )),
                    "expected missing sidecar refusal before fetch, got {:?}",
                    reasons
                );
            }
            other => panic!("expected Stop::Refused, got {:?}", other),
        }
        let (_, written) = rules::load(&ws.path().join(CATALOG)).unwrap();
        assert_eq!(
            written.at("tools").unwrap().as_list().unwrap()[0]
                .at("version")
                .unwrap()
                .py_str(),
            "1.50.0"
        );
    }

    fn fake_release(asset_names: &[&str]) -> Value {
        let assets: Vec<Value> = asset_names
            .iter()
            .map(|n| json::dict(vec![("name", json::s(*n))]))
            .collect();
        json::dict(vec![
            ("draft", Value::Bool(false)),
            ("prerelease", Value::Bool(false)),
            ("assets", Value::Arr(assets)),
        ])
    }

    fn setup_await_workspace(
        listed_code: &str,
        manifest_code: &str,
        include_github: bool,
    ) -> (TempDir, Value, Value) {
        let (ws, _) = setup_bump_workspace("");
        let root = ws.path();
        std::fs::create_dir_all(root.join("apps/desktop/vitruvian-code")).unwrap();
        std::fs::write(
            root.join("apps/desktop/vitruvian-code/.release-please-manifest.json"),
            format!(r#"{{"apps/desktop/vitruvian-code": "{}"}}"#, manifest_code),
        )
        .unwrap();

        let mut tools = vec![json::loads(&format!(
            r#"{{
                "id": "dev.vitruvian.code",
                "name": {{"en": "Vitruvian Code"}},
                "publisher": "VitruvianSoftware",
                "summary": {{"en": "Runs Antigravity."}},
                "version": "{}",
                "protocol": "2",
                "minimumAppVersion": "3.72.1",
                "source": "https://github.com/VitruvianSoftware/vitruvian-code",
                "download": {{
                    "url": "https://github.com/VitruvianSoftware/vitruvian-code/releases/download/v{}/vitruvian-code-tool-{}.zip",
                    "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
                    "size": 100
                }},
                "uses": ["notify"],
                "commands": [{{"id": "quickPrompt", "title": {{"en": "Open Quick Prompt"}}}}]
            }}"#,
            listed_code, listed_code, listed_code
        ))
        .unwrap()];

        let mut source_rows = vec![json::loads(
            r#"{
                "id": "dev.vitruvian.code",
                "repo": "VitruvianSoftware/vitruvian-code",
                "tagPrefix": "v",
                "asset": "vitruvian-code-tool-{version}.zip",
                "architectures": {
                    "arm64": "vitruvian-code-tool-{version}-arm64.zip",
                    "x86_64": "vitruvian-code-tool-{version}-x86_64.zip"
                },
                "uploader": "ipv1337",
                "universal": true,
                "releaseManifest": "apps/desktop/vitruvian-code/.release-please-manifest.json"
            }"#,
        )
        .unwrap()];

        if include_github {
            std::fs::create_dir_all(root.join("apps/extensions/atrium/vitruvian-github")).unwrap();
            std::fs::write(
                root.join("apps/extensions/atrium/vitruvian-github/.release-please-manifest.json"),
                r#"{"apps/extensions/atrium/vitruvian-github": "1.7.0"}"#,
            )
            .unwrap();
            tools.push(
                json::loads(
                    r#"{
                    "id": "dev.vitruvian.github",
                    "name": {"en": "Vitruvian GitHub"},
                    "publisher": "VitruvianSoftware",
                    "summary": {"en": "Shows PRs."},
                    "version": "1.7.0",
                    "protocol": "2",
                    "minimumAppVersion": "3.46.0",
                    "source": "https://github.com/VitruvianSoftware/vitruvian-github",
                    "download": {
                        "url": "https://github.com/VitruvianSoftware/vitruvian-github/releases/download/v1.7.0/github-tool-1.7.0.zip",
                        "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
                        "size": 100
                    },
                    "uses": ["notify"],
                    "commands": [{"id": "refresh", "title": {"en": "Refresh"}}]
                }"#,
                )
                .unwrap(),
            );
            source_rows.push(
                json::loads(
                    r#"{
                    "id": "dev.vitruvian.github",
                    "repo": "VitruvianSoftware/vitruvian-github",
                    "tagPrefix": "v",
                    "asset": "github-tool-{version}.zip",
                    "uploader": "github-actions[bot]",
                    "universal": true,
                    "releaseManifest": "apps/extensions/atrium/vitruvian-github/.release-please-manifest.json"
                }"#,
                )
                .unwrap(),
            );
        }

        let catalog = json::dict(vec![
            ("version", json::int(1)),
            ("generated", json::s("2026-11-29T00:00:00Z")),
            ("tools", Value::Arr(tools)),
        ]);
        let sources = json::dict(vec![("sources", Value::Arr(source_rows))]);
        (ws, catalog, sources)
    }

    #[test]
    fn load_sources_validates_release_manifest() {
        let tmp = TempDir::new().unwrap();
        for bad in [
            r#"{"sources":[{"id":"a.b","repo":"x/y","tagPrefix":"v","asset":"a-{version}.zip","uploader":"u","releaseManifest":""}]}"#,
            r#"{"sources":[{"id":"a.b","repo":"x/y","tagPrefix":"v","asset":"a-{version}.zip","uploader":"u","releaseManifest":123}]}"#,
        ] {
            let p = tmp.path().join("sources.json");
            std::fs::write(&p, bad).unwrap();
            assert!(load_sources(&p.to_string_lossy()).is_err(), "{}", bad);
        }
    }

    #[test]
    fn await_skips_already_listed_version() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.53.4", true);
        let mut fetches = 0usize;
        let mut sleeps = Vec::new();
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                fetches += 1;
                Ok(None)
            },
            3600,
            60,
            &mut || 0,
            &mut |s| sleeps.push(s),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(fetches, 0);
        assert!(sleeps.is_empty());
        assert!(!outcome.ready);
        assert!(!outcome.timed_out);
        assert_eq!(
            outcome.lines,
            vec![
                "dev.vitruvian.code 1.53.4: already-listed".to_string(),
                "dev.vitruvian.github 1.7.0: already-listed".to_string(),
            ]
        );
    }

    #[test]
    fn await_ready_immediately() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let mut fetches = 0usize;
        let mut sleeps = Vec::new();
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |repo, tag| {
                fetches += 1;
                assert_eq!(repo, "VitruvianSoftware/vitruvian-code");
                assert_eq!(tag, "v1.54.0");
                Ok(Some(fake_release(&[
                    "vitruvian-code-tool-1.54.0.zip",
                    "vitruvian-code-tool-1.54.0.zip.sha256",
                    "vitruvian-code-tool-1.54.0-arm64.zip",
                    "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                    "vitruvian-code-tool-1.54.0-x86_64.zip",
                    "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                ])))
            },
            3600,
            60,
            &mut || 0,
            &mut |s| sleeps.push(s),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(fetches, 1);
        assert!(sleeps.is_empty());
        assert!(outcome.ready);
        assert!(!outcome.timed_out);
        assert_eq!(
            outcome.lines,
            vec!["dev.vitruvian.code 1.54.0: ready (v1.54.0)".to_string()]
        );
    }

    #[test]
    fn await_asset_appears_after_n_polls() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let mut polls = 0usize;
        let mut sleeps = Vec::new();
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                polls += 1;
                match polls {
                    1 => Ok(None),
                    2 => Ok(Some(fake_release(&[
                        "vitruvian-code-tool-1.54.0.zip",
                        "vitruvian-code-tool-1.54.0-arm64.zip",
                        "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                        "vitruvian-code-tool-1.54.0-x86_64.zip",
                        "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                    ]))),
                    _ => Ok(Some(fake_release(&[
                        "vitruvian-code-tool-1.54.0.zip",
                        "vitruvian-code-tool-1.54.0.zip.sha256",
                        "vitruvian-code-tool-1.54.0-arm64.zip",
                        "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                        "vitruvian-code-tool-1.54.0-x86_64.zip",
                        "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                    ]))),
                }
            },
            300,
            60,
            &mut || clock.get(),
            &mut |s| {
                sleeps.push(s);
                clock.set(clock.get() + s);
            },
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(polls, 3);
        assert_eq!(sleeps, vec![60, 60]);
        assert!(outcome.ready);
        assert!(!outcome.timed_out);
        assert_eq!(
            outcome.lines,
            vec!["dev.vitruvian.code 1.54.0: ready (v1.54.0)".to_string()]
        );
    }

    #[test]
    fn await_waits_when_sidecar_missing() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let mut polls = 0usize;
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                polls += 1;
                Ok(Some(fake_release(&[
                    "vitruvian-code-tool-1.54.0.zip",
                    "vitruvian-code-tool-1.54.0-arm64.zip",
                    "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                    "vitruvian-code-tool-1.54.0-x86_64.zip",
                    "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                ])))
            },
            120,
            60,
            &mut || clock.get(),
            &mut |s| clock.set(clock.get() + s),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(polls, 3);
        assert!(!outcome.ready);
        assert!(outcome.timed_out);
        assert_eq!(outcome.lines.len(), 1);
        assert!(outcome.lines[0].contains("timeout after 120s"));
        assert!(outcome.lines[0].contains("vitruvian-code-tool-1.54.0.zip.sha256"));
    }

    #[test]
    fn await_waits_when_arch_asset_missing() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                Ok(Some(fake_release(&[
                    "vitruvian-code-tool-1.54.0.zip",
                    "vitruvian-code-tool-1.54.0.zip.sha256",
                    "vitruvian-code-tool-1.54.0-arm64.zip",
                    "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                ])))
            },
            60,
            60,
            &mut || clock.get(),
            &mut |s| clock.set(clock.get() + s),
            &mut |_| {},
        )
        .unwrap();
        assert!(!outcome.ready);
        assert!(outcome.timed_out);
        assert!(outcome.lines[0].contains("vitruvian-code-tool-1.54.0-x86_64.zip"));
        assert!(outcome.lines[0].contains("vitruvian-code-tool-1.54.0-x86_64.zip.sha256"));
    }

    #[test]
    fn await_timeout_lists_missing_assets() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", true);
        let clock = std::cell::Cell::new(0u64);
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| Ok(None),
            90,
            60,
            &mut || clock.get(),
            &mut |s| clock.set(clock.get() + s),
            &mut |_| {},
        )
        .unwrap();
        assert!(!outcome.ready);
        assert!(outcome.timed_out);
        assert_eq!(outcome.lines.len(), 2);
        assert_eq!(
            outcome.lines[0],
            "dev.vitruvian.github 1.7.0: already-listed"
        );
        assert_eq!(
            outcome.lines[1],
            "dev.vitruvian.code 1.54.0: timeout after 90s (v1.54.0 not found; missing: vitruvian-code-tool-1.54.0.zip, vitruvian-code-tool-1.54.0.zip.sha256, vitruvian-code-tool-1.54.0-arm64.zip, vitruvian-code-tool-1.54.0-arm64.zip.sha256, vitruvian-code-tool-1.54.0-x86_64.zip, vitruvian-code-tool-1.54.0-x86_64.zip.sha256)"
        );
    }

    #[test]
    fn write_github_output_appends_ready() {
        let dir = TempDir::new().unwrap();
        let out = dir.path().join("github_output.txt");
        std::fs::write(&out, "existing=1\n").unwrap();
        write_github_output_to(&out, true).unwrap();
        write_github_output_to(&out, false).unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        assert_eq!(text, "existing=1\nready=true\nready=false\n");
    }

    fn http_err(code: u16, headers: &[(&str, &str)], body: &str) -> ReleaseError {
        ReleaseError::Http(crate::http::Response {
            code,
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: body.as_bytes().to_vec(),
        })
    }

    #[test]
    fn await_recovers_after_503() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let mut polls = 0usize;
        let mut sleeps = Vec::new();
        let mut emitted = Vec::new();
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                polls += 1;
                if polls == 1 {
                    Err(http_err(
                        503,
                        &[],
                        r#"{"message":"Service temporarily unavailable"}"#,
                    ))
                } else {
                    Ok(Some(fake_release(&[
                        "vitruvian-code-tool-1.54.0.zip",
                        "vitruvian-code-tool-1.54.0.zip.sha256",
                        "vitruvian-code-tool-1.54.0-arm64.zip",
                        "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                        "vitruvian-code-tool-1.54.0-x86_64.zip",
                        "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                    ])))
                }
            },
            300,
            60,
            &mut || clock.get(),
            &mut |s| {
                sleeps.push(s);
                clock.set(clock.get() + s);
            },
            &mut |line| emitted.push(line.to_string()),
        )
        .unwrap();
        assert_eq!(polls, 2);
        assert_eq!(sleeps, vec![60]);
        assert!(outcome.ready);
        assert!(!outcome.timed_out);
        assert_eq!(
            outcome.lines,
            vec!["dev.vitruvian.code 1.54.0: ready (v1.54.0)".to_string()]
        );
        assert_eq!(emitted.len(), 2);
        assert!(emitted[0].contains("HTTP 503"), "{:?}", emitted);
    }

    #[test]
    fn await_times_out_after_only_5xx_errors() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let mut polls = 0usize;
        let mut emitted = Vec::new();
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                polls += 1;
                match polls {
                    1 => Err(http_err(502, &[], "")),
                    2 => Err(http_err(503, &[], "")),
                    _ => Err(http_err(504, &[], r#"{"message":"Gateway Timeout"}"#)),
                }
            },
            120,
            60,
            &mut || clock.get(),
            &mut |s| clock.set(clock.get() + s),
            &mut |line| emitted.push(line.to_string()),
        )
        .unwrap();
        assert_eq!(polls, 3);
        assert!(!outcome.ready);
        assert!(outcome.timed_out);
        assert_eq!(outcome.lines.len(), 1);
        let line = &outcome.lines[0];
        assert!(line.contains("timeout after 120s"), "{}", line);
        assert!(line.contains("HTTP 504: Gateway Timeout"), "{}", line);
        for asset in [
            "vitruvian-code-tool-1.54.0.zip",
            "vitruvian-code-tool-1.54.0.zip.sha256",
            "vitruvian-code-tool-1.54.0-arm64.zip",
            "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
            "vitruvian-code-tool-1.54.0-x86_64.zip",
            "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
        ] {
            assert!(line.contains(asset), "missing {} in {}", asset, line);
        }
        assert_eq!(emitted.len(), 4);
    }

    #[test]
    fn await_fails_immediately_on_401() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let mut polls = 0usize;
        let mut sleeps = Vec::new();
        let err = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                polls += 1;
                Err(http_err(401, &[], r#"{"message":"Bad credentials"}"#))
            },
            3600,
            60,
            &mut || clock.get(),
            &mut |s| {
                sleeps.push(s);
                clock.set(clock.get() + s);
            },
            &mut |_| {},
        )
        .unwrap_err();
        assert_eq!(polls, 1);
        assert!(sleeps.is_empty());
        assert!(err.msg.contains("HTTP 401"), "{}", err.msg);
    }

    #[test]
    fn await_retries_rate_limit_and_io_errors_and_fails_on_non_rate_limit_403_and_422() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let mut polls = 0usize;
        let mut emitted = Vec::new();
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                polls += 1;
                match polls {
                    1 => Err(http_err(429, &[], r#"{"message":"too many requests"}"#)),
                    2 => Err(http_err(403, &[("x-ratelimit-remaining", "0")], "")),
                    3 => Err(http_err(
                        403,
                        &[],
                        r#"{"message":"API Rate Limit exceeded"}"#,
                    )),
                    4 => Err(ReleaseError::Io("connection reset by peer".into())),
                    _ => Ok(Some(fake_release(&[
                        "vitruvian-code-tool-1.54.0.zip",
                        "vitruvian-code-tool-1.54.0.zip.sha256",
                        "vitruvian-code-tool-1.54.0-arm64.zip",
                        "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                        "vitruvian-code-tool-1.54.0-x86_64.zip",
                        "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                    ]))),
                }
            },
            600,
            60,
            &mut || clock.get(),
            &mut |s| clock.set(clock.get() + s),
            &mut |line| emitted.push(line.to_string()),
        )
        .unwrap();
        assert_eq!(polls, 5);
        assert!(outcome.ready);
        assert!(!outcome.timed_out);
        assert_eq!(emitted.len(), 5);

        for bad in [
            http_err(
                403,
                &[("x-ratelimit-remaining", "4999")],
                r#"{"message":"Resource not accessible by integration"}"#,
            ),
            http_err(422, &[], r#"{"message":"Validation Failed"}"#),
        ] {
            let mut bad_opt = Some(bad);
            let mut bad_polls = 0usize;
            let mut bad_sleeps = Vec::new();
            let err = await_releases(
                &ws.path().to_string_lossy(),
                &catalog,
                &sources,
                &mut |_, _| {
                    bad_polls += 1;
                    Err(bad_opt.take().unwrap())
                },
                3600,
                60,
                &mut || 0,
                &mut |s| bad_sleeps.push(s),
                &mut |_| {},
            )
            .unwrap_err();
            assert_eq!(bad_polls, 1, "{}", err.msg);
            assert!(bad_sleeps.is_empty(), "{}", err.msg);
        }
    }

    #[test]
    fn await_retries_http_200_stream_reset() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let mut polls = 0usize;
        let mut sleeps = Vec::new();
        let mut emitted = Vec::new();
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                polls += 1;
                if polls == 1 {
                    Err(http_err(200, &[], ""))
                } else {
                    Ok(Some(fake_release(&[
                        "vitruvian-code-tool-1.54.0.zip",
                        "vitruvian-code-tool-1.54.0.zip.sha256",
                        "vitruvian-code-tool-1.54.0-arm64.zip",
                        "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                        "vitruvian-code-tool-1.54.0-x86_64.zip",
                        "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                    ])))
                }
            },
            300,
            60,
            &mut || clock.get(),
            &mut |s| {
                sleeps.push(s);
                clock.set(clock.get() + s);
            },
            &mut |line| emitted.push(line.to_string()),
        )
        .unwrap();
        assert_eq!(polls, 2);
        assert_eq!(sleeps, vec![60]);
        assert!(outcome.ready);
        assert!(!outcome.timed_out);
        assert_eq!(
            outcome.lines,
            vec!["dev.vitruvian.code 1.54.0: ready (v1.54.0)".to_string()]
        );
        assert!(emitted[0].contains("HTTP 200"), "{:?}", emitted);
    }

    #[test]
    fn await_writes_ready_true_when_row1_ready_and_row2_times_out() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", true);
        std::fs::write(
            ws.path()
                .join("apps/extensions/atrium/vitruvian-github/.release-please-manifest.json"),
            r#"{"apps/extensions/atrium/vitruvian-github": "1.8.0"}"#,
        )
        .unwrap();
        let out = ws.path().join("github_output.txt");
        let clock = std::cell::Cell::new(0u64);
        let code = run_await_to(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |repo, tag| {
                if repo == "VitruvianSoftware/vitruvian-code" && tag == "v1.54.0" {
                    Ok(Some(fake_release(&[
                        "vitruvian-code-tool-1.54.0.zip",
                        "vitruvian-code-tool-1.54.0.zip.sha256",
                        "vitruvian-code-tool-1.54.0-arm64.zip",
                        "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                        "vitruvian-code-tool-1.54.0-x86_64.zip",
                        "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                    ])))
                } else {
                    Ok(None)
                }
            },
            60,
            60,
            &mut || clock.get(),
            &mut |s| clock.set(clock.get() + s),
            &mut |_| {},
            Some(&out),
        )
        .unwrap();
        assert_eq!(code, 1);
        assert_eq!(
            std::fs::read_to_string(&out).unwrap_or_default(),
            "ready=true\n"
        );
    }

    #[test]
    fn await_writes_ready_true_when_row1_ready_and_row2_fails_fatally() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", true);
        std::fs::write(
            ws.path()
                .join("apps/extensions/atrium/vitruvian-github/.release-please-manifest.json"),
            r#"{"apps/extensions/atrium/vitruvian-github": "1.8.0"}"#,
        )
        .unwrap();
        let out = ws.path().join("github_output.txt");
        let clock = std::cell::Cell::new(0u64);
        let err = run_await_to(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |repo, tag| {
                if repo == "VitruvianSoftware/vitruvian-code" && tag == "v1.54.0" {
                    Ok(Some(fake_release(&[
                        "vitruvian-code-tool-1.54.0.zip",
                        "vitruvian-code-tool-1.54.0.zip.sha256",
                        "vitruvian-code-tool-1.54.0-arm64.zip",
                        "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                        "vitruvian-code-tool-1.54.0-x86_64.zip",
                        "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                    ])))
                } else {
                    Err(http_err(401, &[], r#"{"message":"Bad credentials"}"#))
                }
            },
            60,
            60,
            &mut || clock.get(),
            &mut |s| clock.set(clock.get() + s),
            &mut |_| {},
            Some(&out),
        )
        .unwrap_err();
        assert!(err.msg.contains("HTTP 401"), "{}", err.msg);
        assert_eq!(
            std::fs::read_to_string(&out).unwrap_or_default(),
            "ready=true\n"
        );
    }

    #[test]
    fn await_fails_fast_on_non_single_entry_manifest() {
        for bad in ["{}", r#"{"a":"1.0.0","b":"2.0.0"}"#, r#"["1.0.0"]"#] {
            let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
            std::fs::write(
                ws.path()
                    .join("apps/desktop/vitruvian-code/.release-please-manifest.json"),
                bad,
            )
            .unwrap();
            let mut fetches = 0usize;
            let mut sleeps = Vec::new();
            let err = await_releases(
                &ws.path().to_string_lossy(),
                &catalog,
                &sources,
                &mut |_, _| {
                    fetches += 1;
                    Ok(None)
                },
                3600,
                60,
                &mut || 0,
                &mut |s| sleeps.push(s),
                &mut |_| {},
            )
            .unwrap_err();
            assert_eq!(fetches, 0, "{}", bad);
            assert!(sleeps.is_empty(), "{}", bad);
            assert!(
                err.msg.contains("single-entry JSON object"),
                "{}: {}",
                bad,
                err.msg
            );
        }
    }

    #[test]
    fn await_fails_fast_on_non_semver_manifest_version() {
        for bad in ["not-a-version", "v1.54.0", ""] {
            let (ws, catalog, sources) = setup_await_workspace("1.53.4", bad, false);
            let mut fetches = 0usize;
            let mut sleeps = Vec::new();
            let err = await_releases(
                &ws.path().to_string_lossy(),
                &catalog,
                &sources,
                &mut |_, _| {
                    fetches += 1;
                    Ok(None)
                },
                3600,
                60,
                &mut || 0,
                &mut |s| sleeps.push(s),
                &mut |_| {},
            )
            .unwrap_err();
            assert_eq!(fetches, 0, "{:?}", bad);
            assert!(sleeps.is_empty(), "{:?}", bad);
            assert!(err.msg.contains("semver"), "{:?}: {}", bad, err.msg);
        }
    }

    #[test]
    fn await_waits_while_release_is_draft() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let mut polls = 0usize;
        let mut sleeps = Vec::new();
        let all_assets = &[
            "vitruvian-code-tool-1.54.0.zip",
            "vitruvian-code-tool-1.54.0.zip.sha256",
            "vitruvian-code-tool-1.54.0-arm64.zip",
            "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
            "vitruvian-code-tool-1.54.0-x86_64.zip",
            "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
        ];
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                polls += 1;
                let mut rel = fake_release(all_assets);
                if polls == 1 {
                    if let Value::Obj(ref mut fields) = rel {
                        fields.dict_insert("draft", Value::Bool(true));
                    }
                }
                Ok(Some(rel))
            },
            300,
            60,
            &mut || clock.get(),
            &mut |s| {
                sleeps.push(s);
                clock.set(clock.get() + s);
            },
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(polls, 2);
        assert_eq!(sleeps, vec![60]);
        assert!(outcome.ready);
        assert!(!outcome.timed_out);
    }

    #[test]
    fn await_waits_when_release_has_zero_assets() {
        let (ws, catalog, sources) = setup_await_workspace("1.53.4", "1.54.0", false);
        let clock = std::cell::Cell::new(0u64);
        let mut polls = 0usize;
        let mut sleeps = Vec::new();
        let outcome = await_releases(
            &ws.path().to_string_lossy(),
            &catalog,
            &sources,
            &mut |_, _| {
                polls += 1;
                if polls == 1 {
                    Ok(Some(fake_release(&[])))
                } else {
                    Ok(Some(fake_release(&[
                        "vitruvian-code-tool-1.54.0.zip",
                        "vitruvian-code-tool-1.54.0.zip.sha256",
                        "vitruvian-code-tool-1.54.0-arm64.zip",
                        "vitruvian-code-tool-1.54.0-arm64.zip.sha256",
                        "vitruvian-code-tool-1.54.0-x86_64.zip",
                        "vitruvian-code-tool-1.54.0-x86_64.zip.sha256",
                    ])))
                }
            },
            300,
            60,
            &mut || clock.get(),
            &mut |s| {
                sleeps.push(s);
                clock.set(clock.get() + s);
            },
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(polls, 2);
        assert_eq!(sleeps, vec![60]);
        assert!(outcome.ready);
        assert!(!outcome.timed_out);
    }

    #[test]
    fn parse_gh_release_output_classifies_headers_and_errors() {
        let ok = parse_gh_release_output(
            "o/r",
            "v1.0.0",
            true,
            b"HTTP/2.0 200 OK\r\nContent-Type: application/json\r\n\r\n{\"tag_name\":\"v1.0.0\"}",
            b"",
        )
        .unwrap()
        .unwrap();
        assert_eq!(ok.at("tag_name").unwrap().py_str(), "v1.0.0");

        let not_found = parse_gh_release_output(
            "o/r",
            "v1.0.0",
            false,
            b"HTTP/2.0 404 Not Found\r\n\r\n{\"message\":\"Not Found\"}",
            b"gh: Not Found (HTTP 404)\n",
        )
        .unwrap();
        assert!(not_found.is_none());

        match parse_gh_release_output(
            "o/r",
            "v1.0.0",
            false,
            b"HTTP/2.0 403 Forbidden\r\nX-RateLimit-Remaining: 0\r\n\r\n{\"message\":\"forbidden\"}",
            b"gh: forbidden (HTTP 403)\n",
        )
        .unwrap_err()
        {
            ReleaseError::Http(resp) => {
                assert_eq!(resp.code, 403);
                assert!(is_rate_limited_403(&resp));
            }
            other => panic!("expected Http 403, got {:?}", other),
        }

        match parse_gh_release_output(
            "o/r",
            "v1.0.0",
            false,
            b"HTTP/2.0 503 Service Unavailable\r\n\r\n{}",
            b"gh: HTTP 503\n",
        )
        .unwrap_err()
        {
            ReleaseError::Http(resp) => assert_eq!(resp.code, 503),
            other => panic!("expected Http 503, got {:?}", other),
        }

        match parse_gh_release_output(
            "o/r",
            "v1.0.0",
            false,
            b"",
            b"Get \"https://api.github.com/\": dial tcp: i/o timeout\n",
        )
        .unwrap_err()
        {
            ReleaseError::Io(msg) => assert!(msg.contains("i/o timeout"), "{}", msg),
            other => panic!("expected Io, got {:?}", other),
        }

        match parse_gh_release_output(
            "o/r",
            "v1.0.0",
            false,
            b"",
            b"To get started with GitHub CLI, please run:  gh auth login\n",
        )
        .unwrap_err()
        {
            ReleaseError::Other(c) => assert!(c.msg.contains("gh auth login"), "{}", c.msg),
            other => panic!("expected Other, got {:?}", other),
        }
    }

    #[test]
    fn from_manifest_deduplicates_panel_placements() {
        let manifest = json::loads(
            r#"{
                "id": "dev.vitruvian.remote",
                "version": "0.1.73",
                "protocol": "2",
                "name": {"en": "Vitruvian Remote"},
                "publisher": "VitruvianSoftware",
                "description": {"en": "Remote"},
                "uses": ["notify"],
                "contributes": {
                    "commands": [],
                    "panels": [
                        {"id": "remote", "placement": "island"},
                        {"id": "sms", "placement": "window"},
                        {"id": "phoneFiles", "placement": "window"},
                        {"id": "settings", "placement": "settings"}
                    ]
                }
            }"#,
        )
        .unwrap();
        let mut entry = json::loads(
            r#"{
                "id": "dev.vitruvian.remote",
                "version": "0.1.72",
                "protocol": "2",
                "name": {"en": "Vitruvian Remote"},
                "publisher": "VitruvianSoftware",
                "summary": {"en": "Remote"},
                "uses": ["notify"],
                "commands": [],
                "panels": ["island", "settings"]
            }"#,
        )
        .unwrap();
        let changed = from_manifest(&mut entry, &manifest).unwrap();
        assert_eq!(changed, vec!["panels".to_string()]);
        assert_eq!(
            json::dumps_plain(&entry.get_v("panels").unwrap()),
            r#"["island", "window", "settings"]"#
        );
        if let Value::Obj(d) = &mut entry {
            d.dict_insert("version", json::s("0.1.73"));
        }
        assert!(rules::manifest_problems(&entry, &manifest)
            .unwrap()
            .is_empty());
    }
}
