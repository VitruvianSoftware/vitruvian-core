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

//! Build, stamp, and publish the TinkerGlass release zip (`tinkerglass-<version>.zip` + `.sha256`)
//! to a GitHub Release.
//!
//! `GRADE` selects the rung:
//!   GRADE=beta        (push to main)  rolling prerelease `tinkerglass-beta-latest`;
//!                     assets are overwritten and the tag is moved to HEAD.
//!   GRADE=production  (release event) attach the assets to the release-please
//!                     release named by `RELEASE_TAG` (`tinkerglass-vX.Y.Z`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const TAG_PREFIX: &str = "tinkerglass-v";
pub const BETA_TAG: &str = "tinkerglass-beta-latest";
pub const PKG: &str = "apps/embedded/tinkerglass";

pub trait Runner {
    fn status(&self, program: &str, args: &[String], cwd: &Path) -> Result<i32, String>;
    fn succeeds(&self, program: &str, args: &[String], cwd: &Path) -> bool;
    fn capture(&self, program: &str, args: &[String], cwd: &Path) -> Option<String>;
    fn var(&self, name: &str) -> Option<String>;
}

pub struct RealRunner;

impl Runner for RealRunner {
    fn status(&self, program: &str, args: &[String], cwd: &Path) -> Result<i32, String> {
        let st = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .status()
            .map_err(|e| format!("failed to run {}: {}", program, e))?;
        Ok(st.code().unwrap_or(1))
    }
    fn succeeds(&self, program: &str, args: &[String], cwd: &Path) -> bool {
        Command::new(program)
            .args(args)
            .current_dir(cwd)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    fn capture(&self, program: &str, args: &[String], cwd: &Path) -> Option<String> {
        let out = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }
    fn var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
}

#[derive(Debug, Clone)]
pub struct PublishConfig {
    pub root: PathBuf,
    pub grade: String,
    pub sha: String,
    pub tag: String,
    pub manifest_version: String,
    pub version: String,
    pub is_beta: bool,
}

fn sv(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

pub fn resolve_root(r: &dyn Runner) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if let Some(ws) = r.var("BUILD_WORKSPACE_DIRECTORY").filter(|w| !w.is_empty()) {
        return PathBuf::from(ws);
    }
    r.capture("git", &sv(&["rev-parse", "--show-toplevel"]), &cwd)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or(cwd)
}

pub fn resolve_config(r: &dyn Runner) -> Result<PublishConfig, String> {
    let root = resolve_root(r);
    let grade = r
        .var("GRADE")
        .filter(|g| !g.is_empty())
        .unwrap_or_else(|| "beta".into());
    let sha = match r.var("GITHUB_SHA").filter(|s| !s.is_empty()) {
        Some(s) => s,
        None => r
            .capture("git", &sv(&["rev-parse", "HEAD"]), &root)
            .ok_or("git rev-parse HEAD failed and GITHUB_SHA is unset")?,
    };
    let short_sha = &sha[..7.min(sha.len())];
    let manifest_version = read_manifest_version(&root)?;

    let (tag, version) = match grade.as_str() {
        "beta" => (
            r.var("TAG")
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| BETA_TAG.into()),
            format!("{}-beta.{}", manifest_version, short_sha),
        ),
        "production" => {
            let tag = r.var("RELEASE_TAG").unwrap_or_default();
            if tag.is_empty() {
                return Err(format!(
                    "publish: GRADE=production needs RELEASE_TAG={}X.Y.Z (the release-please tag); refusing to guess",
                    TAG_PREFIX
                ));
            }
            if !tag.starts_with(TAG_PREFIX) {
                return Err(format!(
                    "publish: RELEASE_TAG={} is not a {}* release; another component's release reached this rung",
                    tag, TAG_PREFIX
                ));
            }
            let version = tag[TAG_PREFIX.len()..].to_string();
            if version != manifest_version {
                return Err(format!(
                    "publish: RELEASE_TAG={} expects version {}, but .release-please-manifest.json has {}",
                    tag, version, manifest_version
                ));
            }
            (tag, version)
        }
        other => {
            return Err(format!(
                "publish: unknown GRADE={} (beta|production)",
                other
            ))
        }
    };

    Ok(PublishConfig {
        root,
        is_beta: grade == "beta",
        grade,
        sha,
        tag,
        manifest_version,
        version,
    })
}

pub fn read_manifest_version(root: &Path) -> Result<String, String> {
    let path = root.join(PKG).join(".release-please-manifest.json");
    let content =
        fs::read_to_string(&path).map_err(|e| format!("read {}: {}", path.display(), e))?;
    let key = format!("\"{}\"", PKG);
    let at = content
        .find(&key)
        .ok_or_else(|| format!("{}: no {} entry", path.display(), key))?;
    let rest = content[at + key.len()..].trim_start();
    let rest = rest
        .strip_prefix(':')
        .ok_or_else(|| format!("{}: malformed {} entry", path.display(), key))?
        .trim_start();
    let rest = rest
        .strip_prefix('"')
        .ok_or_else(|| format!("{}: {} is not a string", path.display(), key))?;
    let end = rest
        .find('"')
        .ok_or_else(|| format!("{}: unterminated version", path.display()))?;
    Ok(rest[..end].to_string())
}

pub fn build_info_json(cfg: &PublishConfig, built_at: &str) -> String {
    format!(
        "{{\n  \"version\": \"{}\",\n  \"grade\": \"{}\",\n  \"commit\": \"{}\",\n  \"builtAt\": \"{}\",\n  \"target\": \"DJI Goggles 3\",\n  \"license\": \"AGPL-3.0-or-later\"\n}}\n",
        cfg.version, cfg.grade, cfg.sha, built_at
    )
}

pub fn beta_notes(cfg: &PublishConfig, built_at: &str) -> String {
    format!(
        "Latest Beta Build: {}\nCommit: {}\nBuilt: {}\n\nArtifacts Included:\n* tinkerglass-{}.zip: Device bundle + static web installer + local server (`serve.mjs`)\n* tinkerglass-{}.zip.sha256: SHA-256 checksum\n* build_info.json: version / grade / commit stamp",
        cfg.version, cfg.sha, built_at, cfg.version, cfg.version
    )
}

fn run(r: &dyn Runner, prog: &str, args: &[String], cwd: &Path, what: &str) -> Result<(), String> {
    match r.status(prog, args, cwd)? {
        0 => Ok(()),
        c => Err(format!("{} failed (exit {})", what, c)),
    }
}

fn work_dir(r: &dyn Runner) -> PathBuf {
    let base = match r.var("RUNNER_TEMP").filter(|t| !t.is_empty()) {
        Some(t) => PathBuf::from(t),
        None => {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            std::env::temp_dir().join(format!(
                "tinkerglass-publish-{}-{}",
                std::process::id(),
                nanos
            ))
        }
    };
    base.join("tinkerglass-dist")
}

fn make_writable(p: &Path) -> Result<(), String> {
    let mut perm = fs::metadata(p)
        .map_err(|e| format!("stat {}: {}", p.display(), e))?
        .permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    fs::set_permissions(p, perm).map_err(|e| format!("chmod {}: {}", p.display(), e))
}

fn rewrite_sha256_line(raw: &str, asset_name: &str) -> Result<String, String> {
    let digest = raw
        .split_whitespace()
        .next()
        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| format!("malformed sha256 output: {}", raw.trim()))?;
    Ok(format!("{}  {}\n", digest, asset_name))
}

pub fn publish(cfg: &PublishConfig, r: &dyn Runner) -> Result<(), String> {
    eprintln!(
        "=== tinkerglass publish: grade={} version={} tag={} commit={} ===",
        cfg.grade, cfg.version, cfg.tag, cfg.sha
    );
    let root = &cfg.root;

    run(
        r,
        "bazel",
        &sv(&["build", &format!("//{}:release_zip", PKG)]),
        root,
        "bazel build release_zip",
    )?;

    let built_zip_name = format!("tinkerglass-{}.zip", cfg.manifest_version);
    let built_sha_name = format!("{}.sha256", built_zip_name);
    let target_zip_name = format!("tinkerglass-{}.zip", cfg.version);
    let target_sha_name = format!("{}.sha256", target_zip_name);

    let work = work_dir(r);
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("mkdir {}: {}", work.display(), e))?;

    let src_zip = root.join(format!("bazel-bin/{}/{}", PKG, built_zip_name));
    let dst_zip = work.join(&target_zip_name);
    fs::copy(&src_zip, &dst_zip).map_err(|e| format!("copy {}: {}", src_zip.display(), e))?;
    make_writable(&dst_zip)?;

    let src_sha = root.join(format!("bazel-bin/{}/{}", PKG, built_sha_name));
    let raw_sha =
        fs::read_to_string(&src_sha).map_err(|e| format!("read {}: {}", src_sha.display(), e))?;
    let dst_sha = work.join(&target_sha_name);
    fs::write(&dst_sha, rewrite_sha256_line(&raw_sha, &target_zip_name)?)
        .map_err(|e| format!("write {}: {}", dst_sha.display(), e))?;

    let built_at = r
        .capture("date", &sv(&["-u", "+%Y-%m-%dT%H:%M:%SZ"]), root)
        .ok_or("date -u failed")?;
    let dst_info = work.join("build_info.json");
    fs::write(&dst_info, build_info_json(cfg, &built_at))
        .map_err(|e| format!("write build_info.json: {}", e))?;

    if cfg.is_beta && !r.succeeds("gh", &sv(&["release", "view", &cfg.tag]), root) {
        run(
            r,
            "gh",
            &sv(&[
                "release",
                "create",
                &cfg.tag,
                "--prerelease",
                "--target",
                &cfg.sha,
                "--title",
                "TinkerGlass (Beta Rolling Release)",
                "--notes",
                "Rolling pre-release built automatically from commits landing on main.",
            ]),
            root,
            "gh release create",
        )?;
    }

    let upload = vec![
        "release".to_string(),
        "upload".to_string(),
        cfg.tag.clone(),
        dst_zip.to_string_lossy().to_string(),
        dst_sha.to_string_lossy().to_string(),
        dst_info.to_string_lossy().to_string(),
        "--clobber".to_string(),
    ];
    run(r, "gh", &upload, root, "gh release upload")?;

    if cfg.is_beta {
        run(
            r,
            "gh",
            &sv(&[
                "api",
                "-X",
                "PATCH",
                &format!("repos/{{owner}}/{{repo}}/git/refs/tags/{}", cfg.tag),
                "-f",
                &format!("sha={}", cfg.sha),
                "-F",
                "force=true",
            ]),
            root,
            "gh api PATCH tag",
        )?;
        run(
            r,
            "gh",
            &sv(&[
                "release",
                "edit",
                &cfg.tag,
                "--notes",
                &beta_notes(cfg, &built_at),
            ]),
            root,
            "gh release edit",
        )?;
    }

    eprintln!(
        "=== tinkerglass publish complete: {} ({}, {}) ===",
        cfg.tag, cfg.version, cfg.grade
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    type Call = (String, Vec<String>, PathBuf);

    struct Fake {
        vars: HashMap<String, String>,
        calls: RefCell<Vec<Call>>,
        root: PathBuf,
        release_exists: bool,
        fail: Option<&'static str>,
    }

    impl Fake {
        fn new(root: &Path, vars: &[(&str, &str)]) -> Self {
            Fake {
                vars: vars
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                calls: RefCell::new(vec![]),
                root: root.to_path_buf(),
                release_exists: false,
                fail: None,
            }
        }
        fn log(&self, p: &str, a: &[String], c: &Path) {
            self.calls
                .borrow_mut()
                .push((p.into(), a.to_vec(), c.to_path_buf()));
        }
        fn lines(&self) -> Vec<String> {
            self.calls
                .borrow()
                .iter()
                .map(|(p, a, _)| format!("{} {}", p, a.join(" ")))
                .collect()
        }
    }

    impl Runner for Fake {
        fn status(&self, p: &str, a: &[String], c: &Path) -> Result<i32, String> {
            self.log(p, a, c);
            if p == "bazel" {
                let d = self.root.join(format!("bazel-bin/{}", PKG));
                fs::create_dir_all(&d).unwrap();
                fs::write(d.join("tinkerglass-0.3.0.zip"), b"PK-FAKE").unwrap();
                fs::write(
                    d.join("tinkerglass-0.3.0.zip.sha256"),
                    format!("{}  tinkerglass-0.3.0.zip\n", "a".repeat(64)),
                )
                .unwrap();
            }
            if let Some(f) = self.fail {
                if format!("{} {}", p, a.join(" ")).contains(f) {
                    return Ok(1);
                }
            }
            Ok(0)
        }
        fn succeeds(&self, p: &str, a: &[String], c: &Path) -> bool {
            self.log(p, a, c);
            self.release_exists
        }
        fn capture(&self, p: &str, a: &[String], _c: &Path) -> Option<String> {
            match p {
                "date" => Some("2026-01-02T03:04:05Z".into()),
                "git" if a.contains(&"HEAD".to_string()) => Some("f".repeat(40)),
                _ => None,
            }
        }
        fn var(&self, n: &str) -> Option<String> {
            self.vars.get(n).cloned()
        }
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tg-pub-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn workspace(name: &str) -> PathBuf {
        let root = tmpdir(name);
        let pkg = root.join(PKG);
        fs::create_dir_all(&pkg).unwrap();
        fs::write(
            pkg.join(".release-please-manifest.json"),
            "{\n  \"apps/embedded/tinkerglass\": \"0.3.0\"\n}\n",
        )
        .unwrap();
        root
    }

    fn cfg(root: &Path, grade: &str) -> PublishConfig {
        let beta = grade == "beta";
        PublishConfig {
            root: root.to_path_buf(),
            grade: grade.into(),
            sha: "abcdef1234567890abcdef1234567890abcdef12".into(),
            tag: if beta {
                BETA_TAG.into()
            } else {
                "tinkerglass-v0.3.0".into()
            },
            manifest_version: "0.3.0".into(),
            version: if beta {
                "0.3.0-beta.abcdef1".into()
            } else {
                "0.3.0".into()
            },
            is_beta: beta,
        }
    }

    fn envs(root: &Path, extra: &[(&str, &str)]) -> Fake {
        let mut v = vec![
            ("BUILD_WORKSPACE_DIRECTORY", root.to_str().unwrap()),
            ("GITHUB_SHA", "abcdef1234567890"),
        ];
        v.extend_from_slice(extra);
        Fake::new(root, &v)
    }

    #[test]
    fn beta_defaults() {
        let root = workspace("beta-cfg");
        let c = resolve_config(&envs(&root, &[("GRADE", "beta")])).unwrap();
        assert!(c.is_beta);
        assert_eq!(c.tag, BETA_TAG);
        assert_eq!(c.version, "0.3.0-beta.abcdef1");
        assert_eq!(resolve_config(&envs(&root, &[])).unwrap().grade, "beta");
    }

    #[test]
    fn production_rules() {
        let root = workspace("prod-cfg");
        let c = resolve_config(&envs(
            &root,
            &[
                ("GRADE", "production"),
                ("RELEASE_TAG", "tinkerglass-v0.3.0"),
            ],
        ))
        .unwrap();
        assert!(!c.is_beta);
        assert_eq!(c.version, "0.3.0");
        assert!(resolve_config(&envs(&root, &[("GRADE", "production")]))
            .unwrap_err()
            .contains("refusing to guess"));
        assert!(resolve_config(&envs(
            &root,
            &[
                ("GRADE", "production"),
                ("RELEASE_TAG", "vitruvian-deck-v0.3.0"),
            ],
        ))
        .unwrap_err()
        .contains("is not a tinkerglass-v*"));
        assert!(resolve_config(&envs(
            &root,
            &[
                ("GRADE", "production"),
                ("RELEASE_TAG", "tinkerglass-v9.9.9"),
            ],
        ))
        .unwrap_err()
        .contains(".release-please-manifest.json"));
    }

    #[test]
    fn beta_publish_uploads_and_moves_tag() {
        let root = workspace("beta-run");
        let f = envs(
            &root,
            &[("RUNNER_TEMP", root.join("tmp").to_str().unwrap())],
        );
        let c = cfg(&root, "beta");
        publish(&c, &f).unwrap();

        let l = f.lines();
        assert_eq!(l[0], format!("bazel build //{}:release_zip", PKG));
        assert!(l.contains(&format!("gh release view {}", BETA_TAG)));
        assert!(l
            .iter()
            .any(|x| x.starts_with(&format!("gh release create {}", BETA_TAG))));
        let up = l
            .iter()
            .find(|x| x.starts_with("gh release upload"))
            .unwrap();
        assert!(up.contains("tinkerglass-0.3.0-beta.abcdef1.zip"));
        assert!(up.contains("tinkerglass-0.3.0-beta.abcdef1.zip.sha256"));
        assert!(up.contains("build_info.json"));
        assert!(up.contains("--clobber"));

        let sha_written = fs::read_to_string(
            root.join("tmp/tinkerglass-dist/tinkerglass-0.3.0-beta.abcdef1.zip.sha256"),
        )
        .unwrap();
        assert_eq!(
            sha_written,
            format!("{}  tinkerglass-0.3.0-beta.abcdef1.zip\n", "a".repeat(64))
        );
        assert!(l.iter().any(|x| x
            .contains("api -X PATCH repos/{owner}/{repo}/git/refs/tags/tinkerglass-beta-latest")));
    }

    #[test]
    fn production_uploads_without_touching_tag() {
        let root = workspace("prod-run");
        let f = envs(
            &root,
            &[("RUNNER_TEMP", root.join("tmp").to_str().unwrap())],
        );
        publish(&cfg(&root, "production"), &f).unwrap();
        let l = f.lines();
        assert!(l
            .iter()
            .any(|x| x.starts_with("gh release upload tinkerglass-v0.3.0")));
        assert!(!l
            .iter()
            .any(|x| x.contains("release view") || x.contains("api -X PATCH")));
    }
}
