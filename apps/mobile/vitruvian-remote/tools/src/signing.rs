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

//! Signing Vitruvian Remote with its release key.
//!
//! Releases used to ship the APK Bazel signs with the public Android debug key,
//! built in fastbuild, which rules_android marks debuggable. A release is now
//! built with `-c opt` (not debuggable), aligned, signed with the release key
//! (APK Signature Scheme v2 and v3; v1 is useless at minSdk 26), and refused
//! unless its only signer is the certificate pinned in [`PINNED_CERT_FILE`].
//!
//! The key itself never enters Bazel: a key in the build graph would land in the
//! action cache and, with remote caching on, on BuildBuddy. It reaches the
//! release job as GitHub Environment secrets and is written to a private temp
//! directory only for `apksigner`.
//!
//! Standard library only: the release job compiles this crate with plain
//! `rustc` (see the workflow), so there is no base64 or JSON crate to lean on.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The release certificate's SHA-256, lower-case hex, one line. While this file
/// is absent the release keeps the old debug-key path, so this change can land
/// before the key exists; once committed, every release must be signed by it.
pub const PINNED_CERT_FILE: &str = "release-signing-cert.sha256";

/// The keystore (PKCS #12), base64.
pub const KEYSTORE_ENV: &str = "REMOTE_SIGNING_KEYSTORE_B64";
/// Its password. Handed to apksigner as `env:` so it never appears in argv.
pub const PASSWORD_ENV: &str = "REMOTE_SIGNING_KEYSTORE_PASSWORD";
/// The key's alias inside the keystore.
pub const KEY_ALIAS: &str = "release";

/// The build-tools the repo pins (MODULE.bazel `build_tools_version`).
pub const BUILD_TOOLS_VERSION: &str = "37.0.0";

/// Removes the key's variables from a child that has no use for them.
pub fn without_key(mut cmd: Command) -> Command {
    cmd.env_remove(KEYSTORE_ENV).env_remove(PASSWORD_ENV);
    cmd
}

/// Whether the release key's secrets are in the environment.
pub fn key_in_env() -> bool {
    !env::var(KEYSTORE_ENV).unwrap_or_default().trim().is_empty()
}

/// Once the release key exists its secrets are set, and then the pin must be
/// too: a pin that went missing (deleted, renamed, the wrong directory) must
/// not quietly drop a release back onto the public debug key, which no
/// installed copy could update to.
pub fn require_pin_when_key_present(pinned: bool) -> Result<(), String> {
    pin_required(pinned, key_in_env())
}

pub fn pin_required(pinned: bool, key_present: bool) -> Result<(), String> {
    if key_present && !pinned {
        return Err(format!(
            "the release key's secrets are set but {PINNED_CERT_FILE} is missing; refusing to \
             fall back to the debug key. Commit the fingerprint release-keygen wrote."
        ));
    }
    Ok(())
}

/// `aa:BB:cc…` or `aabbcc…` -> lower-case hex without separators, or None if it
/// is not a SHA-256.
pub fn normalize_fingerprint(text: &str) -> Option<String> {
    let hex: String = text
        .trim()
        .chars()
        .filter(|c| *c != ':' && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex)
    } else {
        None
    }
}

/// The pinned fingerprint in `app_dir`, if the file exists. An existing but
/// malformed file is an error, never "not pinned".
pub fn pinned_fingerprint(app_dir: &Path) -> Result<Option<String>, String> {
    let path = app_dir.join(PINNED_CERT_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => {
            let line = text
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with('#'))
                .unwrap_or("");
            normalize_fingerprint(line)
                .map(Some)
                .ok_or_else(|| format!("{} is not a SHA-256 fingerprint", path.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("could not read {}: {}", path.display(), e)),
    }
}

/// Every distinct certificate SHA-256 `apksigner verify --print-certs` reports.
pub fn signer_digests(verify_output: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in verify_output.lines() {
        if let Some(idx) = line.find("certificate SHA-256 digest:") {
            let value = &line[idx + "certificate SHA-256 digest:".len()..];
            if let Some(hex) = normalize_fingerprint(value) {
                if !out.contains(&hex) {
                    out.push(hex);
                }
            }
        }
    }
    out
}

fn scheme_verified(verify_output: &str, scheme: &str) -> bool {
    let wanted = format!("Verified using {} scheme", scheme);
    verify_output
        .lines()
        .any(|l| l.starts_with(&wanted) && l.trim_end().ends_with("true"))
}

/// Null when the signed APK is what a release must be; otherwise why not.
///
/// `verify_output` is `apksigner verify --verbose --print-certs`, `badging` is
/// `aapt2 dump badging`. Exactly one signer, and it is the pinned one; v2 and v3
/// both verified; not debuggable.
pub fn release_problem(verify_output: &str, badging: &str, pinned: &str) -> Option<String> {
    if !verify_output.lines().any(|l| l.trim() == "Verifies") {
        return Some("apksigner does not verify the APK".to_string());
    }
    for scheme in ["v2", "v3"] {
        if !scheme_verified(verify_output, scheme) {
            return Some(format!(
                "the APK is not signed with APK Signature Scheme {scheme}"
            ));
        }
    }
    let signers = signer_digests(verify_output);
    if signers.len() != 1 {
        return Some(format!(
            "expected exactly one signing certificate, found {}: {}",
            signers.len(),
            signers.join(", ")
        ));
    }
    if signers[0] != pinned {
        return Some(format!(
            "the APK is signed by {} but the pinned release certificate is {}",
            signers[0], pinned
        ));
    }
    if badging.contains("application-debuggable") {
        return Some("the APK is debuggable; a release must be built with -c opt".to_string());
    }
    None
}

/// Standard base64 (with or without padding, whitespace ignored).
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    fn value(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a') as u32 + 26),
            b'0'..=b'9' => Some((c - b'0') as u32 + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let body: &[u8] = {
        let mut end = clean.len();
        while end > 0 && clean[end - 1] == b'=' {
            end -= 1;
        }
        &clean[..end]
    };
    if body.len() % 4 == 1 {
        return Err("base64 input has an impossible length".to_string());
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for chunk in body.chunks(4) {
        let mut acc: u32 = 0;
        for (i, &c) in chunk.iter().enumerate() {
            let v = value(c).ok_or_else(|| format!("invalid base64 character {:?}", c as char))?;
            acc |= v << (18 - 6 * i as u32);
        }
        let bytes = [(acc >> 16) as u8, (acc >> 8) as u8, acc as u8];
        out.extend_from_slice(&bytes[..chunk.len() - 1]);
    }
    Ok(out)
}

/// Standard base64 with padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.len();
        let acc = (chunk[0] as u32) << 16
            | (if n > 1 { chunk[1] as u32 } else { 0 }) << 8
            | if n > 2 { chunk[2] as u32 } else { 0 };
        out.push(A[(acc >> 18) as usize & 63] as char);
        out.push(A[(acc >> 12) as usize & 63] as char);
        out.push(if n > 1 {
            A[(acc >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if n > 2 {
            A[acc as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// `build-tools/<BUILD_TOOLS_VERSION>` if present, else the newest installed.
pub fn pick_build_tools(installed: &[String]) -> Option<String> {
    if installed.iter().any(|v| v == BUILD_TOOLS_VERSION) {
        return Some(BUILD_TOOLS_VERSION.to_string());
    }
    fn key(v: &str) -> Vec<u64> {
        v.split(|c: char| !c.is_ascii_digit())
            .filter_map(|p| p.parse().ok())
            .collect()
    }
    installed
        .iter()
        .filter(|v| v.chars().next().map_or(false, |c| c.is_ascii_digit()))
        .max_by_key(|v| key(v))
        .cloned()
}

pub fn build_tools_dir(android_home: &Path) -> Result<PathBuf, String> {
    let root = android_home.join("build-tools");
    let installed: Vec<String> = fs::read_dir(&root)
        .map_err(|e| format!("no build-tools under {}: {}", root.display(), e))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let version = pick_build_tools(&installed)
        .ok_or_else(|| format!("no build-tools installed under {}", root.display()))?;
    if version != BUILD_TOOLS_VERSION {
        println!(
            "==> build-tools {} is not installed; using {}",
            BUILD_TOOLS_VERSION, version
        );
    }
    Ok(root.join(version))
}

fn run(cmd: &mut Command, what: &str) -> Result<String, String> {
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run {what}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{what} failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A directory only this user can read, removed when dropped.
pub struct PrivateDir(pub PathBuf);

impl PrivateDir {
    pub fn new(label: &str) -> Result<Self, String> {
        let dir = env::temp_dir().join(format!("{}-{}", label, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("cannot restrict {}: {e}", dir.display()))?;
        }
        Ok(PrivateDir(dir))
    }
}

impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Write the keystore from [`KEYSTORE_ENV`] into `dir`, failing clearly when the
/// release secrets are missing.
pub fn keystore_from_env(dir: &Path) -> Result<PathBuf, String> {
    let b64 = env::var(KEYSTORE_ENV).unwrap_or_default();
    if b64.trim().is_empty() || env::var(PASSWORD_ENV).unwrap_or_default().is_empty() {
        return Err(format!(
            "{KEYSTORE_ENV} and {PASSWORD_ENV} must be set: a release is signed with the release \
             key (the vitruvian-remote-release environment's secrets)"
        ));
    }
    let bytes = base64_decode(&b64).map_err(|e| format!("{KEYSTORE_ENV}: {e}"))?;
    let path = dir.join("release.p12");
    fs::write(&path, bytes).map_err(|e| format!("cannot write the keystore: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}

/// Align `unsigned` and sign it into `out` with the release key, then check it
/// against `pinned`. `min_sdk` is the app's. On any failure `out` is removed,
/// so a wrongly signed APK is never left behind.
pub fn sign_release(
    tools: &Path,
    unsigned: &Path,
    out: &Path,
    min_sdk: &str,
    pinned: &str,
) -> Result<(), String> {
    let result = sign_and_check(tools, unsigned, out, min_sdk, pinned);
    if result.is_err() {
        let _ = fs::remove_file(out);
    }
    result
}

fn sign_and_check(
    tools: &Path,
    unsigned: &Path,
    out: &Path,
    min_sdk: &str,
    pinned: &str,
) -> Result<(), String> {
    let dir = PrivateDir::new("vitruvian-remote-signing")?;
    let keystore = keystore_from_env(&dir.0)?;
    let aligned = dir.0.join("aligned.apk");
    run(
        Command::new(tools.join("zipalign"))
            .args(["-P", "16", "-f", "4"])
            .arg(unsigned)
            .arg(&aligned),
        "zipalign",
    )?;
    run(
        Command::new(tools.join("apksigner"))
            .arg("sign")
            .arg("--ks")
            .arg(&keystore)
            .args(["--ks-pass", &format!("env:{PASSWORD_ENV}")])
            .args(["--ks-key-alias", KEY_ALIAS])
            .args(["--v1-signing-enabled", "false"])
            .args(["--v2-signing-enabled", "true"])
            .args(["--v3-signing-enabled", "true"])
            // v4 writes an .idsig beside the APK for incremental installs from a
            // computer; a downloaded update has no use for it.
            .args(["--v4-signing-enabled", "false"])
            .args(["--min-sdk-version", min_sdk])
            .arg("--out")
            .arg(out)
            .arg(&aligned),
        "apksigner sign",
    )?;
    check_release(tools, out, min_sdk, pinned)
}

/// Fail unless `apk` is signed only by `pinned`, with v2 and v3, and is not
/// debuggable.
pub fn check_release(tools: &Path, apk: &Path, min_sdk: &str, pinned: &str) -> Result<(), String> {
    let verify = run(
        Command::new(tools.join("apksigner"))
            .args([
                "verify",
                "--verbose",
                "--print-certs",
                "--min-sdk-version",
                min_sdk,
            ])
            .arg(apk),
        "apksigner verify",
    )?;
    let badging = run(
        Command::new(tools.join("aapt2"))
            .args(["dump", "badging"])
            .arg(apk),
        "aapt2 dump badging",
    )?;
    match release_problem(&verify, &badging, pinned) {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIN: &str = "47b42072184838f0c58a786c18d4ed0f10572db5a1f34dda2e7b98f6e0d7322f";

    fn verify_output(digests: &[&str], v2: bool, v3: bool) -> String {
        let mut s = String::from("Verifies\nVerified using v1 scheme (JAR signing): false\n");
        s.push_str(&format!(
            "Verified using v2 scheme (APK Signature Scheme v2): {v2}\n"
        ));
        s.push_str(&format!(
            "Verified using v3 scheme (APK Signature Scheme v3): {v3}\n"
        ));
        for (i, d) in digests.iter().enumerate() {
            s.push_str(&format!(
                "Signer #{} certificate SHA-256 digest: {}\n",
                i + 1,
                d
            ));
            s.push_str(&format!("V3.0 Signer: certificate SHA-256 digest: {}\n", d));
        }
        s
    }

    const BADGING: &str = "package: name='dev.vitruvian.remote' versionCode='182'\n";

    #[test]
    fn fingerprints_normalize_from_keytool_and_apksigner_forms() {
        let colons = "47:B4:20:72:18:48:38:F0:C5:8A:78:6C:18:D4:ED:0F:10:57:2D:B5:A1:F3:4D:DA:2E:7B:98:F6:E0:D7:32:2F";
        assert_eq!(normalize_fingerprint(colons).as_deref(), Some(PIN));
        assert_eq!(
            normalize_fingerprint(&format!(" {PIN}\n")).as_deref(),
            Some(PIN)
        );
        assert_eq!(normalize_fingerprint("abc"), None);
        assert_eq!(normalize_fingerprint(&"z".repeat(64)), None);
    }

    #[test]
    fn a_release_signed_only_by_the_pinned_key_passes() {
        assert_eq!(
            release_problem(&verify_output(&[PIN], true, true), BADGING, PIN),
            None
        );
    }

    #[test]
    fn the_debug_key_or_any_other_signer_is_refused() {
        let debug = "6379dd".to_string() + &"0".repeat(58);
        let p = release_problem(&verify_output(&[&debug], true, true), BADGING, PIN).unwrap();
        assert!(p.contains("pinned release certificate"), "{p}");
        let two =
            release_problem(&verify_output(&[PIN, &debug], true, true), BADGING, PIN).unwrap();
        assert!(two.contains("exactly one"), "{two}");
        let none = release_problem(&verify_output(&[], true, true), BADGING, PIN).unwrap();
        assert!(none.contains("exactly one"), "{none}");
    }

    #[test]
    fn missing_schemes_unverified_or_debuggable_apks_are_refused() {
        assert!(
            release_problem(&verify_output(&[PIN], false, true), BADGING, PIN)
                .unwrap()
                .contains("v2")
        );
        assert!(
            release_problem(&verify_output(&[PIN], true, false), BADGING, PIN)
                .unwrap()
                .contains("v3")
        );
        let unverified = verify_output(&[PIN], true, true).replacen("Verifies\n", "", 1);
        assert!(release_problem(&unverified, BADGING, PIN)
            .unwrap()
            .contains("does not verify"));
        let debuggable = format!("{BADGING}application-debuggable\n");
        assert!(
            release_problem(&verify_output(&[PIN], true, true), &debuggable, PIN)
                .unwrap()
                .contains("debuggable")
        );
    }

    #[test]
    fn the_pin_file_is_optional_but_never_silently_malformed() {
        let dir = env::temp_dir().join(format!("signing-pin-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(pinned_fingerprint(&dir).unwrap(), None);
        fs::write(
            dir.join(PINNED_CERT_FILE),
            format!("# release key\n{PIN}\n"),
        )
        .unwrap();
        assert_eq!(pinned_fingerprint(&dir).unwrap().as_deref(), Some(PIN));
        fs::write(dir.join(PINNED_CERT_FILE), "not a fingerprint\n").unwrap();
        assert!(pinned_fingerprint(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_present_key_without_a_pin_is_refused() {
        assert!(pin_required(true, true).is_ok());
        assert!(pin_required(true, false).is_ok());
        assert!(pin_required(false, false).is_ok()); // before the key exists
        assert!(pin_required(false, true)
            .unwrap_err()
            .contains("refusing to fall back"));
    }

    #[test]
    fn children_that_do_not_sign_never_see_the_key() {
        let cmd = without_key(Command::new("true"));
        let removed: Vec<_> = cmd
            .get_envs()
            .filter(|(_, v)| v.is_none())
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect();
        assert!(removed.contains(&KEYSTORE_ENV.to_string()));
        assert!(removed.contains(&PASSWORD_ENV.to_string()));
    }

    #[test]
    fn base64_round_trips_every_length() {
        for len in 0..40usize {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            let text = base64_encode(&bytes);
            assert_eq!(base64_decode(&text).unwrap(), bytes, "len {len}");
            let wrapped: String = text
                .as_bytes()
                .chunks(7)
                .map(|c| String::from_utf8_lossy(c).into_owned())
                .collect::<Vec<_>>()
                .join("\n");
            assert_eq!(base64_decode(&wrapped).unwrap(), bytes, "wrapped len {len}");
        }
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert!(base64_decode("TW!u").is_err());
        assert!(base64_decode("A").is_err());
    }

    #[test]
    fn build_tools_prefers_the_pinned_version_then_the_newest() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            pick_build_tools(&s(&["35.0.0", "37.0.0", "36.0.0"])).as_deref(),
            Some(BUILD_TOOLS_VERSION)
        );
        assert_eq!(
            pick_build_tools(&s(&["34.0.0", "36.1.0", "36.0.0", "docs"])).as_deref(),
            Some("36.1.0")
        );
        assert_eq!(pick_build_tools(&s(&[])), None);
    }
}
