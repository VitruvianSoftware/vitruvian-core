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

//! `bazel run //apps/mobile/vitruvian-remote/tools:release-keygen -- --backup-dir <dir>`
//!
//! Creates Vitruvian Remote's release signing key, once. It writes:
//!   - the keystore and its password into the Bitwarden-backed secrets store
//!     (`tools/sync-env-secrets/secrets/vitruvian-remote-release/`), from where
//!     `bw-push` backs them up and `apply` makes them the release job's secrets;
//!   - an offline copy into `--backup-dir` (a USB stick, ideally encrypted);
//!   - the certificate's SHA-256 into the app's `release-signing-cert.sha256`,
//!     which is committed so every release is checked against it.
//!
//! Losing this key means no installed copy can ever be updated again, so it
//! refuses to overwrite an existing key, refuses a backup inside the repo, and
//! refuses an empty store (an un-pulled store pushed to Bitwarden would replace
//! the other environments' secrets).

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::signing::{self, KEYSTORE_ENV, KEY_ALIAS, PASSWORD_ENV, PINNED_CERT_FILE};

/// The GitHub Environment whose secrets hold the key.
pub const ENVIRONMENT: &str = "vitruvian-remote-release";

/// keytool's distinguished name. The commas in the company name are escaped:
/// unescaped, keytool reads "LLC" as a separate attribute and fails.
pub const DNAME: &str =
    "CN=Vitruvian Software\\, LLC, O=Vitruvian Software\\, LLC, L=Irvine, ST=California, C=US";

/// About 30 years: the key has to outlive the app.
pub const VALIDITY_DAYS: &str = "10950";

/// The SHA-256 line of `keytool -list -v`.
pub fn keytool_sha256(listing: &str) -> Option<String> {
    listing
        .lines()
        .map(str::trim)
        .find_map(|l| l.strip_prefix("SHA256:"))
        .and_then(signing::normalize_fingerprint)
}

/// The store has been pulled from Bitwarden: it holds some other environment.
pub fn store_is_pulled(environments: &[String]) -> bool {
    environments
        .iter()
        .any(|e| e != ENVIRONMENT && !e.starts_with('.'))
}

/// `path` is outside `repo` (both made absolute by the caller).
pub fn outside(path: &Path, repo: &Path) -> bool {
    !path.starts_with(repo)
}

fn private_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("cannot restrict {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Remove what a failed run wrote, newest first.
fn rollback(written: &[PathBuf]) {
    for path in written.iter().rev() {
        let _ = fs::remove_file(path);
    }
}

fn random_password() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("cannot read /dev/urandom: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn absolute(path: &Path, base: &Path) -> PathBuf {
    let p = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    fs::canonicalize(&p).unwrap_or(p)
}

pub fn run(args: &[String]) -> i32 {
    match generate(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

fn generate(args: &[String]) -> Result<(), String> {
    let repo = env::var("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .map_err(|_| "run me with `bazel run`".to_string())?;
    let cwd = env::var("BUILD_WORKING_DIRECTORY")
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo.clone());
    let backup = args
        .iter()
        .position(|a| a == "--backup-dir")
        .and_then(|i| args.get(i + 1))
        .ok_or("--backup-dir <dir> is required: an offline copy (a USB stick) is not optional")?;
    let backup_dir = absolute(Path::new(backup), &cwd);
    let repo = fs::canonicalize(&repo).unwrap_or(repo);
    if !outside(&backup_dir, &repo) {
        return Err(format!(
            "{} is inside the repository; the offline copy must live outside it",
            backup_dir.display()
        ));
    }

    let store = repo.join("tools/sync-env-secrets/secrets");
    let environments: Vec<String> = fs::read_dir(&store)
        .map(|it| {
            it.filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    if !store_is_pulled(&environments) {
        return Err(
            "the secrets store is empty. Run `bazel run //tools/sync-env-secrets:unlock` and \
             `bazel run //tools/sync-env-secrets:bw-pull` first, so bw-push afterwards keeps \
             every other environment's secrets"
                .to_string(),
        );
    }
    let env_dir = store.join(ENVIRONMENT);
    let keystore_secret = env_dir.join(KEYSTORE_ENV);
    let password_secret = env_dir.join(PASSWORD_ENV);
    let pin = repo
        .join("apps/mobile/vitruvian-remote")
        .join(PINNED_CERT_FILE);
    let backup_keystore = backup_dir.join("vitruvian-remote-release.p12");
    for existing in [&keystore_secret, &password_secret, &pin, &backup_keystore] {
        if existing.exists() {
            return Err(format!(
                "{} already exists. The release key is made once; never replace it, or no \
                 installed copy can be updated",
                existing.display()
            ));
        }
    }

    let password = random_password()?;
    let work = signing::PrivateDir::new("vitruvian-remote-keygen")?;
    let keystore = work.0.join("release.p12");
    let gen = Command::new("keytool")
        .env("KEYGEN_PASSWORD", &password)
        .arg("-genkeypair")
        .arg("-keystore")
        .arg(&keystore)
        .args(["-storetype", "PKCS12", "-storepass:env", "KEYGEN_PASSWORD"])
        .args(["-alias", KEY_ALIAS, "-keyalg", "RSA", "-keysize", "4096"])
        .args(["-sigalg", "SHA256withRSA", "-validity", VALIDITY_DAYS])
        .args(["-dname", DNAME])
        .output()
        .map_err(|e| format!("cannot run keytool (is a JDK on PATH?): {e}"))?;
    if !gen.status.success() || !keystore.is_file() {
        return Err(format!(
            "keytool failed:\n{}{}",
            String::from_utf8_lossy(&gen.stdout),
            String::from_utf8_lossy(&gen.stderr)
        ));
    }
    let list = Command::new("keytool")
        .env("KEYGEN_PASSWORD", &password)
        .args(["-list", "-v", "-storetype", "PKCS12", "-keystore"])
        .arg(&keystore)
        .args(["-storepass:env", "KEYGEN_PASSWORD", "-alias", KEY_ALIAS])
        .output()
        .map_err(|e| format!("cannot run keytool -list: {e}"))?;
    let fingerprint = keytool_sha256(&String::from_utf8_lossy(&list.stdout))
        .ok_or("could not read the new certificate's SHA-256 from keytool")?;

    let bytes = fs::read(&keystore).map_err(|e| format!("cannot read the keystore: {e}"))?;
    let readme = format!(
        "Vitruvian Remote release signing key (Vitruvian Software, LLC)\n\n\
         vitruvian-remote-release.p12  PKCS #12 keystore, key alias \"{KEY_ALIAS}\"\n\
         Certificate SHA-256: {fingerprint}\n\n\
         The keystore password is in Bitwarden (item vitruvian-core/deploy-env-secrets,\n\
         {ENVIRONMENT}/{PASSWORD_ENV}). Write it on paper and keep it with this drive.\n\
         Losing this key means no installed copy of the app can ever be updated.\n"
    );
    let pin_text = format!(
        "# SHA-256 of Vitruvian Remote's release signing certificate. Every release must be\n\
         # signed by exactly this certificate (tools/src/signing.rs). Never change it: a new\n\
         # key means no installed copy can update.\n{fingerprint}\n"
    );
    // The password first, beside the keystore it opens: the store is the
    // copy bw-push backs up, so it must never hold a key without its password.
    // Any failure removes everything this run wrote, so a retry starts clean
    // instead of meeting a half-made key it refuses to replace.
    let readme_path = backup_dir.join("README.txt");
    let writes: Vec<(&Path, Vec<u8>, bool)> = vec![
        (&password_secret, password.into_bytes(), true),
        (
            &keystore_secret,
            signing::base64_encode(&bytes).into_bytes(),
            true,
        ),
        (&backup_keystore, bytes, true),
        (&readme_path, readme.into_bytes(), true),
        (&pin, pin_text.into_bytes(), false),
    ];
    let mut written: Vec<PathBuf> = Vec::new();
    for (path, content, private) in &writes {
        let result = if *private {
            private_write(path, content)
        } else {
            fs::write(path, content).map_err(|e| format!("cannot write {}: {e}", path.display()))
        };
        if let Err(e) = result {
            rollback(&written);
            return Err(format!(
                "{e}\nNothing was kept; fix the problem and run me again."
            ));
        }
        written.push(path.to_path_buf());
    }

    println!("Created Vitruvian Remote's release key.");
    println!("  Certificate SHA-256: {fingerprint}");
    println!("  Offline copy:        {}", backup_keystore.display());
    println!("  Secrets store:       {}", env_dir.display());
    println!("  Pinned in:           {}", pin.display());
    println!();
    println!("Next, in this order:");
    println!(
        "  1. bazel run //tools/sync-env-secrets:bw-push       # back the key up to Bitwarden"
    );
    println!("  2. bazel run //tools/sync-env-secrets:apply -- {ENVIRONMENT}   # give it to the release job");
    println!("  3. Note the password on paper with the USB copy, then eject the drive.");
    println!(
        "  4. Commit {} in a PR now: until it merges, a release stops at the missing pin.",
        PINNED_CERT_FILE
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fingerprint_is_read_from_keytools_listing() {
        let listing = "Alias name: release\nCertificate fingerprints:\n\t SHA1: 00:11\n\t SHA256: 47:B4:20:72:18:48:38:F0:C5:8A:78:6C:18:D4:ED:0F:10:57:2D:B5:A1:F3:4D:DA:2E:7B:98:F6:E0:D7:32:2F\n";
        assert_eq!(
            keytool_sha256(listing).as_deref(),
            Some("47b42072184838f0c58a786c18d4ed0f10572db5a1f34dda2e7b98f6e0d7322f")
        );
        assert_eq!(keytool_sha256("no fingerprint here"), None);
    }

    #[test]
    fn an_unpulled_store_is_refused() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(!store_is_pulled(&s(&[])));
        assert!(!store_is_pulled(&s(&[ENVIRONMENT])));
        assert!(!store_is_pulled(&s(&[".DS_Store"])));
        assert!(store_is_pulled(&s(&["vitruvian-courier-release"])));
    }

    #[test]
    fn the_backup_must_be_outside_the_repository() {
        let repo = Path::new("/work/vitruvian-core");
        assert!(!outside(Path::new("/work/vitruvian-core/keys"), repo));
        assert!(outside(Path::new("/Volumes/KEYS"), repo));
        assert!(outside(Path::new("/work/vitruvian-core-backup"), repo));
    }

    #[test]
    fn the_company_name_is_escaped_for_keytool() {
        assert!(DNAME.starts_with("CN=Vitruvian Software\\, LLC,"));
        assert_eq!(DNAME.matches("\\,").count(), 2);
    }
}
