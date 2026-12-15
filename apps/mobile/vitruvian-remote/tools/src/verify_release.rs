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

//! `bazel run //apps/mobile/vitruvian-remote/tools:verify-release [-- --feed <url>]`
//!
//! Checks the release phones are offered, the way a phone gets it: reads the
//! live update feed, downloads the APK it names, and fails unless
//!
//! - the APK's size and SHA-256 are the feed's,
//! - it is `dev.vitruvian.remote` at the feed's version,
//! - it is signed only by the pinned release certificate
//!   (`release-signing-cert.sha256`), with v2 and v3, and is not debuggable.
//!
//! The signing checks are the ones the release job runs before uploading
//! ([`signing::check_release`]); this runs them again on the published file.
//! Nothing is installed or changed. The download is removed afterwards unless
//! `--save <apk>` is given: then, and only when every check passes, the checked
//! file is copied there, so what you install is exactly what was checked.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ownership_proof::PACKAGE;
use crate::signing::{self, PrivateDir};

/// What the app's update check reads (UpdateFeed.kt).
pub const LIVE_FEED: &str = "https://vitruviansoftware.dev/updates/android/vitruvian-remote.json";

/// The fields of the update feed this check needs.
#[derive(Debug, PartialEq)]
pub struct FeedEntry {
    pub package: String,
    pub version: String,
    pub version_code: u64,
    pub min_sdk: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// The value of `"key": …` in `json`: a string's contents, or a bare value's
/// text. Enough for the feed, whose keys are each used once.
pub fn json_field(json: &str, key: &str) -> Option<String> {
    let start = json.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = json[start..].trim_start().strip_prefix(':')?.trim_start();
    if let Some(s) = rest.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(out),
                '\\' => out.push(chars.next()?),
                c => out.push(c),
            }
        }
        None
    } else {
        let end = rest
            .find(|c: char| c == ',' || c == '}' || c.is_whitespace())
            .unwrap_or(rest.len());
        Some(rest[..end].to_string()).filter(|v| !v.is_empty())
    }
}

pub fn parse_feed(json: &str) -> Result<FeedEntry, String> {
    let field = |k: &str| json_field(json, k).ok_or(format!("the feed has no {k}"));
    let number = |k: &str| -> Result<u64, String> {
        field(k)?
            .parse()
            .map_err(|_| format!("the feed's {k} is not a number"))
    };
    Ok(FeedEntry {
        package: field("packageName")?,
        version: field("version")?,
        version_code: number("versionCode")?,
        min_sdk: number("minSdk")?.to_string(),
        url: field("url")?,
        size: number("size")?,
        sha256: field("sha256")?.to_ascii_lowercase(),
    })
}

/// `name='…'` from the `package:` line of `aapt2 dump badging`.
pub fn badging_value(badging: &str, name: &str) -> Option<String> {
    let line = badging.lines().find(|l| l.starts_with("package:"))?;
    let key = format!(" {name}='");
    let start = line.find(&key)? + key.len();
    let end = line[start..].find('\'')?;
    Some(line[start..start + end].to_string())
}

/// Null when the downloaded APK is the one the feed describes; otherwise why not.
pub fn feed_problem(feed: &FeedEntry, size: u64, sha256: &str, badging: &str) -> Option<String> {
    if feed.package != PACKAGE {
        return Some(format!("the feed is for {}, not {PACKAGE}", feed.package));
    }
    if !feed.url.starts_with("https://") {
        return Some(format!("the feed's APK address is not https: {}", feed.url));
    }
    if size != feed.size {
        return Some(format!(
            "the APK is {size} bytes but the feed says {}",
            feed.size
        ));
    }
    if sha256 != feed.sha256 {
        return Some(format!(
            "the APK's SHA-256 is {sha256} but the feed says {}",
            feed.sha256
        ));
    }
    let want = [
        ("name", PACKAGE.to_string()),
        ("versionCode", feed.version_code.to_string()),
        ("versionName", feed.version.clone()),
    ];
    for (name, wanted) in want {
        match badging_value(badging, name) {
            Some(v) if v == wanted => {}
            Some(v) => return Some(format!("the APK's {name} is {v}, not {wanted}")),
            None => return Some(format!("aapt2 shows no {name} for the APK")),
        }
    }
    None
}

fn output(cmd: &mut Command, what: &str) -> Result<String, String> {
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run {what}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{what} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn download(url: &str, to: &Path) -> Result<(), String> {
    output(
        Command::new("curl")
            .args(["--fail", "--silent", "--show-error", "--location"])
            .args(["--proto", "=https", "--max-time", "900", "--output"])
            .arg(to)
            .arg(url),
        &format!("downloading {url}"),
    )
    .map(|_| ())
}

fn sha256_of(path: &Path) -> Result<String, String> {
    let text = output(
        Command::new("shasum").args(["-a", "256"]).arg(path),
        "shasum",
    )
    .or_else(|_| output(Command::new("sha256sum").arg(path), "sha256sum"))?;
    text.split_whitespace()
        .next()
        .map(str::to_ascii_lowercase)
        .ok_or("shasum printed nothing".to_string())
}

pub fn run(args: &[String]) -> i32 {
    match verify(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("FAIL: {e}");
            1
        }
    }
}

fn verify(args: &[String]) -> Result<(), String> {
    let repo = env::var("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .map_err(|_| "run me with `bazel run`".to_string())?;
    let feed_url = arg_value(args, "--feed").unwrap_or(LIVE_FEED);
    let save = arg_value(args, "--save").map(|p| {
        let p = Path::new(p);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            env::var("BUILD_WORKING_DIRECTORY")
                .map(PathBuf::from)
                .unwrap_or_else(|_| repo.clone())
                .join(p)
        }
    });
    let pinned = signing::pinned_fingerprint(&repo.join("apps/mobile/vitruvian-remote"))?
        .ok_or("there is no pinned release certificate to check against")?;
    let android_home = env::var("ANDROID_HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .ok_or("ANDROID_HOME must point at an Android SDK")?;
    let tools = signing::build_tools_dir(Path::new(&android_home))?;

    let dir = PrivateDir::new("vitruvian-remote-verify")?;
    let feed_path = dir.0.join("feed.json");
    download(feed_url, &feed_path)?;
    let json = fs::read_to_string(&feed_path).map_err(|e| format!("cannot read the feed: {e}"))?;
    let feed = parse_feed(&json)?;
    println!("Feed     {feed_url}");
    println!(
        "Offers   {} (versionCode {})",
        feed.version, feed.version_code
    );
    println!("APK      {}", feed.url);

    let apk = dir.0.join("release.apk");
    download(&feed.url, &apk)?;
    let size = fs::metadata(&apk).map_err(|e| e.to_string())?.len();
    let sha = sha256_of(&apk)?;
    let badging = output(
        Command::new(tools.join("aapt2"))
            .args(["dump", "badging"])
            .arg(&apk),
        "aapt2 dump badging",
    )?;
    if let Some(problem) = feed_problem(&feed, size, &sha, &badging) {
        return Err(problem);
    }
    println!("Matches  {size} bytes, SHA-256 {sha}");
    signing::check_release(&tools, &apk, &feed.min_sdk, &pinned)?;
    println!("Signer   {pinned} (the pinned release key, and the only signer)");
    println!("Schemes  v2 and v3 verified; not debuggable");
    println!(
        "PASS: {} is the release phones are offered, signed with the release key.",
        feed.version
    );
    if let Some(to) = save {
        fs::copy(&apk, &to).map_err(|e| format!("cannot save to {}: {e}", to.display()))?;
        println!("Saved    {}", to.display());
    }
    Ok(())
}

/// The value after `flag`, if given.
pub fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11";

    fn feed_json() -> String {
        format!(
            "{{\n  \"kind\": \"vitruvian-android-update\",\n  \"schema\": 1,\n  \"packageName\": \"dev.vitruvian.remote\",\n  \"version\": \"0.1.83\",\n  \"versionCode\": 183,\n  \"minSdk\": 26,\n  \"published\": \"2026-12-15\",\n  \"apk\": {{\n    \"url\": \"https://github.com/x/VitruvianRemote-0.1.83.apk\",\n    \"size\": 1234,\n    \"sha256\": \"{}\"\n  }},\n  \"notes\": [\"a \\\"quoted\\\" note\"]\n}}\n",
            SHA.to_ascii_uppercase()
        )
    }

    const BADGING: &str = "package: name='dev.vitruvian.remote' versionCode='183' versionName='0.1.83' platformBuildVersionName='16'\nsdkVersion:'26'\n";

    #[test]
    fn flags_take_the_value_after_them() {
        let args: Vec<String> = ["bin", "--feed", "https://a.test/f.json", "--save", "x.apk"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(arg_value(&args, "--feed"), Some("https://a.test/f.json"));
        assert_eq!(arg_value(&args, "--save"), Some("x.apk"));
        assert_eq!(arg_value(&args, "--other"), None);
        assert_eq!(arg_value(&args[..4], "--save"), None);
    }

    #[test]
    fn the_feed_the_publish_step_writes_parses() {
        let feed = parse_feed(&feed_json()).unwrap();
        assert_eq!(
            feed,
            FeedEntry {
                package: PACKAGE.to_string(),
                version: "0.1.83".to_string(),
                version_code: 183,
                min_sdk: "26".to_string(),
                url: "https://github.com/x/VitruvianRemote-0.1.83.apk".to_string(),
                size: 1234,
                sha256: SHA.to_string(),
            }
        );
    }

    #[test]
    fn the_feed_render_feed_writes_round_trips() {
        let notes = vec!["one".to_string()];
        let json = crate::publish::render_feed(&crate::publish::Feed {
            version: "0.1.83",
            version_code: 183,
            min_sdk: "26",
            published: "2026-12-15",
            url: "https://example.test/a.apk",
            size: 9,
            sha256: SHA,
            notes: &notes,
        });
        let feed = parse_feed(&json).unwrap();
        assert_eq!(feed.version, "0.1.83");
        assert_eq!(feed.version_code, 183);
        assert_eq!(feed.size, 9);
        assert_eq!(feed.url, "https://example.test/a.apk");
    }

    #[test]
    fn a_feed_missing_a_field_is_an_error() {
        let json = feed_json().replace("\"size\"", "\"bytes\"");
        assert_eq!(parse_feed(&json).unwrap_err(), "the feed has no size");
    }

    #[test]
    fn the_apk_the_feed_describes_passes() {
        let feed = parse_feed(&feed_json()).unwrap();
        assert_eq!(feed_problem(&feed, 1234, SHA, BADGING), None);
    }

    #[test]
    fn a_different_file_is_refused() {
        let feed = parse_feed(&feed_json()).unwrap();
        let p = feed_problem(&feed, 1235, SHA, BADGING).unwrap();
        assert!(p.contains("1235 bytes"), "{p}");
        let other = "bb".repeat(32);
        let p = feed_problem(&feed, 1234, &other, BADGING).unwrap();
        assert!(p.contains("SHA-256"), "{p}");
    }

    #[test]
    fn an_apk_at_another_version_or_package_is_refused() {
        let feed = parse_feed(&feed_json()).unwrap();
        let older = BADGING.replace("'183'", "'182'");
        let p = feed_problem(&feed, 1234, SHA, &older).unwrap();
        assert!(p.contains("versionCode is 182"), "{p}");
        let renamed = BADGING.replace("versionName='0.1.83'", "versionName='0.1.82'");
        assert!(feed_problem(&feed, 1234, SHA, &renamed).is_some());
        let other = BADGING.replace("dev.vitruvian.remote", "dev.example");
        assert!(feed_problem(&feed, 1234, SHA, &other).is_some());
    }

    #[test]
    fn a_feed_for_another_package_or_over_http_is_refused() {
        let mut feed = parse_feed(&feed_json()).unwrap();
        feed.url = "http://example.test/a.apk".to_string();
        assert!(feed_problem(&feed, 1234, SHA, BADGING)
            .unwrap()
            .contains("not https"));
        let mut feed = parse_feed(&feed_json()).unwrap();
        feed.package = "dev.example".to_string();
        assert!(feed_problem(&feed, 1234, SHA, BADGING).is_some());
    }
}
