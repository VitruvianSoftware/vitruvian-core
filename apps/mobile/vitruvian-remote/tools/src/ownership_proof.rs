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

//! `bazel run //apps/mobile/vitruvian-remote/tools:ownership-proof -- --token-file <f> --out <apk>`
//!
//! Builds the small APK the Android Developer Console asks for when registering
//! a package name: package `dev.vitruvian.remote`, no code, one asset holding
//! the text the console gives you, signed with the release key. Uploading it
//! proves Vitruvian Software holds the key the app is signed with.
//!
//! The asset's name defaults to `adi-registration.properties`; if the console
//! names a different file, pass `--asset-name`. The console's text goes in the
//! file exactly as given, so copy it into `--token-file` without edits.
//!
//! The key comes from the release job's variables when set, otherwise from the
//! local secrets store `release-keygen` wrote.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::release_keygen::ENVIRONMENT;
use crate::signing::{self, KEYSTORE_ENV, PASSWORD_ENV};

pub const PACKAGE: &str = "dev.vitruvian.remote";
pub const DEFAULT_ASSET: &str = "adi-registration.properties";

/// The proof APK's manifest: the app's package, no code, nothing to launch.
pub fn manifest(min_sdk: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <manifest xmlns:android=\"http://schemas.android.com/apk/res/android\"\n    \
         package=\"{PACKAGE}\"\n    android:versionCode=\"1\"\n    android:versionName=\"ownership-proof\">\n    \
         <uses-sdk android:minSdkVersion=\"{min_sdk}\" />\n    \
         <application android:hasCode=\"false\" />\n\
         </manifest>\n"
    )
}

/// An asset name must be a plain file name: no directories, nothing hidden.
pub fn valid_asset_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The newest `platforms/android-*/android.jar`.
pub fn pick_platform(installed: &[String]) -> Option<String> {
    fn key(v: &str) -> Vec<u64> {
        v.trim_start_matches("android-")
            .split('.')
            .filter_map(|p| p.parse().ok())
            .collect()
    }
    installed
        .iter()
        .filter(|v| v.starts_with("android-") && !key(v).is_empty())
        .max_by_key(|v| key(v))
        .cloned()
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn run_tool(cmd: &mut Command, what: &str) -> Result<(), String> {
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run {what}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{what} failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}

pub fn run(args: &[String]) -> i32 {
    match build(args) {
        Ok(out) => {
            println!("Built {}", out.display());
            println!("Upload it where the Android Developer Console asks for the signed APK.");
            0
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn build(args: &[String]) -> Result<PathBuf, String> {
    let repo = env::var("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .map_err(|_| "run me with `bazel run`".to_string())?;
    let cwd = env::var("BUILD_WORKING_DIRECTORY")
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo.clone());
    let resolve = |p: &str| {
        let p = Path::new(p);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        }
    };
    let token_file = arg_value(args, "--token-file").ok_or("--token-file <file> is required")?;
    let out = resolve(arg_value(args, "--out").ok_or("--out <apk> is required")?);
    let asset = arg_value(args, "--asset-name").unwrap_or(DEFAULT_ASSET);
    if !valid_asset_name(asset) {
        return Err(format!("{asset:?} is not a plain file name"));
    }
    let token =
        fs::read(resolve(token_file)).map_err(|e| format!("cannot read {token_file}: {e}"))?;
    if token.iter().all(|b| b.is_ascii_whitespace()) {
        return Err(format!("{token_file} is empty"));
    }

    let app_dir = repo.join("apps/mobile/vitruvian-remote");
    let pinned = signing::pinned_fingerprint(&app_dir)?.ok_or(
        "there is no release key yet: run //apps/mobile/vitruvian-remote/tools:release-keygen first",
    )?;
    let android_home = env::var("ANDROID_HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .ok_or("ANDROID_HOME must point at an Android SDK")?;
    let android_home = PathBuf::from(android_home);
    let tools = signing::build_tools_dir(&android_home)?;
    let platforms: Vec<String> = fs::read_dir(android_home.join("platforms"))
        .map_err(|e| format!("no platforms in the SDK: {e}"))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            android_home
                .join("platforms")
                .join(n)
                .join("android.jar")
                .is_file()
        })
        .collect();
    let platform =
        pick_platform(&platforms).ok_or("no platforms/android-*/android.jar in the SDK")?;
    let android_jar = android_home
        .join("platforms")
        .join(platform)
        .join("android.jar");

    // The key: the release job's variables, else the local store.
    if env::var(KEYSTORE_ENV).unwrap_or_default().is_empty() {
        let store = repo
            .join("tools/sync-env-secrets/secrets")
            .join(ENVIRONMENT);
        let read = |name: &str| {
            fs::read_to_string(store.join(name))
                .map(|s| s.trim().to_string())
                .map_err(|e| format!("cannot read {}: {e}", store.join(name).display()))
        };
        env::set_var(KEYSTORE_ENV, read(KEYSTORE_ENV)?);
        env::set_var(PASSWORD_ENV, read(PASSWORD_ENV)?);
    }

    let min_sdk = crate::publish::min_sdk_from_build_file(&app_dir.join("BUILD"))
        .unwrap_or_else(|| "26".to_string());
    let work = signing::PrivateDir::new("vitruvian-remote-ownership-proof")?;
    let assets = work.0.join("assets");
    fs::create_dir_all(&assets).map_err(|e| format!("cannot create assets: {e}"))?;
    fs::write(assets.join(asset), &token).map_err(|e| format!("cannot write the asset: {e}"))?;
    let manifest_path = work.0.join("AndroidManifest.xml");
    fs::write(&manifest_path, manifest(&min_sdk))
        .map_err(|e| format!("cannot write the manifest: {e}"))?;
    let unsigned = work.0.join("unsigned.apk");
    run_tool(
        Command::new(tools.join("aapt2"))
            .arg("link")
            .arg("-o")
            .arg(&unsigned)
            .arg("-I")
            .arg(&android_jar)
            .arg("--manifest")
            .arg(&manifest_path)
            .arg("-A")
            .arg(&assets),
        "aapt2 link",
    )?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    signing::sign_release(&tools, &unsigned, &out, &min_sdk, &pinned)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_names_the_apps_package_and_has_no_code() {
        let m = manifest("26");
        assert!(m.contains("package=\"dev.vitruvian.remote\""));
        assert!(m.contains("android:hasCode=\"false\""));
        assert!(m.contains("android:minSdkVersion=\"26\""));
    }

    #[test]
    fn asset_names_are_plain_file_names() {
        assert!(valid_asset_name(DEFAULT_ASSET));
        assert!(!valid_asset_name("../x"));
        assert!(!valid_asset_name("a/b"));
        assert!(!valid_asset_name(".hidden"));
        assert!(!valid_asset_name(""));
    }

    #[test]
    fn the_newest_platform_is_used() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            pick_platform(&s(&[
                "android-35",
                "android-37.2",
                "android-37.0",
                "android-36"
            ]))
            .as_deref(),
            Some("android-37.2")
        );
        assert_eq!(pick_platform(&s(&["sources"])), None);
    }
}
