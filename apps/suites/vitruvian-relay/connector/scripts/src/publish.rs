// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! `bazel run //apps/suites/vitruvian-relay/connector/scripts:publish -- --tag <tag> --dir <dir>`:
//! attaches what `package` wrote (the tarball, its `.sha256` and the Claude
//! Desktop extension `vitruvian-desktop-relay-mcp-<v>.mcpb`) to the GitHub release `<tag>`, then
//! asks GitHub what the release holds and fails unless all three are there at
//! the size they were uploaded. The release workflow
//! runs it after the binaries are notarised. (Vitruvian Speaker 1.12.0 and
//! 1.13.0 were published with no files and a green job: the answer that counts
//! is GitHub's, not the upload command's.)
//!
//! Nothing is uploaded unless the tag is this build's own
//! (`vitruvian-relay-connector-v<version>`), all three files exist and are not
//! empty, the checksum file matches the tarball, and the `.mcpb` is a zip whose
//! manifest is this release's.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::mcpb::{check_file, mcpb_name};
use vitruvian_relay_connector::update::{checksum_name, parse_checksum, sha256_file, tarball_name};
use vitruvian_relay_connector::version::Version;
use vitruvian_relay_connector::Result;

/// `gh`, which the release workflow's runner has and `GH_TOKEN` signs in.
pub trait Gh {
    /// Runs `gh <args>` and returns what it printed; an error carries its
    /// stderr.
    fn run(&self, args: &[String]) -> Result<String>;
}

pub struct SystemGh;

impl Gh for SystemGh {
    fn run(&self, args: &[String]) -> Result<String> {
        let out = Command::new("gh")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run gh: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(format!(
                "gh {} failed: {}",
                args.first().map(String::as_str).unwrap_or(""),
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }
}

/// The files to attach, checked: `(path, size)` for the tarball, the checksum
/// and the extension.
pub fn check_files(dir: &Path, version: &Version) -> Result<Vec<(PathBuf, u64)>> {
    let mut files = Vec::new();
    for name in [
        tarball_name(version),
        checksum_name(version),
        mcpb_name(version),
    ] {
        let path = dir.join(&name);
        let size = std::fs::metadata(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .len();
        if size == 0 {
            return Err(format!("{} is empty", path.display()));
        }
        files.push((path, size));
    }
    let want = parse_checksum(
        &std::fs::read_to_string(&files[1].0)
            .map_err(|e| format!("read {}: {e}", files[1].0.display()))?,
        &tarball_name(version),
    )?;
    let have = sha256_file(&files[0].0)?;
    check_file(&files[2].0, version)?;
    if want != have {
        return Err(format!(
            "{} does not match {} (the tarball changed after it was written?)",
            files[0].0.display(),
            files[1].0.display()
        ));
    }
    Ok(files)
}

/// The names in `gh release view --json assets --jq '.assets[] | "\(.name)\t\(.size)"'`
/// that are missing, empty or not `size` bytes.
pub fn missing_assets(listing: &str, expected: &[(String, u64)]) -> Vec<String> {
    expected
        .iter()
        .filter(|(name, size)| {
            !listing.lines().any(|l| {
                l.split_once('\t')
                    .is_some_and(|(n, s)| n == name && s.trim().parse::<u64>() == Ok(*size))
            })
        })
        .map(|(name, size)| format!("{name} ({size} bytes)"))
        .collect()
}

/// Uploads, then checks GitHub's answer. Returns that answer.
pub fn publish(
    gh: &dyn Gh,
    repo: &str,
    tag: &str,
    dir: &Path,
    version: &Version,
) -> Result<String> {
    if tag != version.tag() {
        return Err(format!(
            "the tag {tag} is not this build's ({}): the files are for vrelay {version}",
            version.tag()
        ));
    }
    let files = check_files(dir, version)?;
    let mut upload = vec!["release".to_string(), "upload".into(), tag.into()];
    upload.extend(files.iter().map(|(p, _)| p.display().to_string()));
    // --clobber: a re-run of a half-finished publish replaces what it left.
    upload.extend(["--repo".into(), repo.into(), "--clobber".into()]);
    gh.run(&upload)?;
    let listing = gh.run(&[
        "release".into(),
        "view".into(),
        tag.into(),
        "--repo".into(),
        repo.into(),
        "--json".into(),
        "assets".into(),
        "--jq".into(),
        r#".assets[] | "\(.name)\t\(.size)""#.into(),
    ])?;
    let expected: Vec<(String, u64)> = files
        .iter()
        .map(|(p, s)| {
            (
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                *s,
            )
        })
        .collect();
    let missing = missing_assets(&listing, &expected);
    if !missing.is_empty() {
        return Err(format!(
            "the release {tag} does not hold {} after the upload; GitHub lists:\n{}",
            missing.join(" and "),
            listing.trim_end()
        ));
    }
    Ok(listing)
}
