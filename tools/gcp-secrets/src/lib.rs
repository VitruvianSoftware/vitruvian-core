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

//! gcp-secrets: gcp-secrets.sh in Rust. Seed and inspect GCP Secret Manager
//! secret VALUES with the identity and project pinned from
//! infrastructure/gcp-identities.tsv. The value is read hidden and handed to
//! gcloud on stdin (`--data-file=-`), never argv; an already-seeded secret is
//! skipped unless --force; a gcloud failure, including the reauth error it
//! exits 0 on, is fatal. Same argv, stdout, stderr and exit codes as the
//! script.

use shell_compat as sh;
use std::process::{Command, Stdio};

/// A fatal exit: the message was already printed; this is the code.
pub struct Exit(pub i32);

fn die(msg: &[u8]) -> Exit {
    sh::err(&sh::cat(&[b"error: ", msg, b"\n"]));
    Exit(1)
}

const USAGE: &str = "usage:
  bazel run //tools/gcp-secrets:status -- <infra-dir> [--account <email>]
  bazel run //tools/gcp-secrets:seed   -- <infra-dir> [--force] [--account <email>] [--from-file <path>] [SECRET_NAME...]

<infra-dir> is the app's Pulumi infra directory as it appears in
infrastructure/gcp-identities.tsv, e.g. apps/suites/vitruvian-tabs/infra/build \u{2014} the identity and
target project are resolved from there, never from ambient gcloud.

Service-account rows (*.iam.gserviceaccount.com) cannot use `gcloud auth login`;
the wrapper uses --impersonate-service-account by default (or CLOUDSDK_AUTH_ACCESS_TOKEN
when set), or pass --account <your-gcloud-email> to act as your human account directly.
Use --from-file <path> (with one SECRET_NAME) to seed multi-line values such as PEM keys.
";

/// Whether `account` is a GCP service account email (`*.iam.gserviceaccount.com`).
pub fn is_service_account(account: &[u8]) -> bool {
    account.ends_with(b".iam.gserviceaccount.com")
}

/// The (account, project) the identity map lists for `dir`, exactly as
/// //tools/pulumi:resolve-identity prints them; both empty when it is not
/// listed (or the map cannot be read).
pub fn resolve_identity(map: &[u8], dir: &[u8]) -> (Vec<u8>, Vec<u8>) {
    pulumi_tools::resolve_identity::resolve(
        &String::from_utf8_lossy(map),
        &String::from_utf8_lossy(dir),
    )
    .map(|(a, p)| (a.into_bytes(), p.into_bytes()))
    .unwrap_or_default()
}

/// The workspace root: $BUILD_WORKSPACE_DIRECTORY under `bazel run`, else two
/// levels above this program (the script used its own directory).
fn workspace() -> Vec<u8> {
    if sh::env_set_nonempty("BUILD_WORKSPACE_DIRECTORY") {
        return sh::env_or_empty("BUILD_WORKSPACE_DIRECTORY");
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().map(|p| p.join("../..")).unwrap_or_default();
    let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
    sh::path_bytes(&dir)
}

/// Resolve a caller-supplied path: under `bazel run`, relative paths are
/// resolved against `$BUILD_WORKING_DIRECTORY` (the shell cwd where the user
/// ran bazel) so `--from-file tools/sync-env-secrets/agent-keys/wren.pem`
/// works from any directory.
fn resolve_user_path(raw: &[u8]) -> std::path::PathBuf {
    let p = std::path::Path::new(sh::os(raw));
    if p.is_absolute() {
        return p.to_path_buf();
    }
    if sh::env_set_nonempty("BUILD_WORKING_DIRECTORY") {
        let base = sh::env_or_empty("BUILD_WORKING_DIRECTORY");
        return std::path::Path::new(sh::os(&base)).join(p);
    }
    p.to_path_buf()
}

/// The number of non-empty lines, `grep -c .` over `printf '%s\n' "$out"`.
pub fn count_lines(out: &[u8]) -> usize {
    out.split(|&c| c == b'\n').filter(|l| !l.is_empty()).count()
}

/// all_secrets' post-processing: each line's last path segment, empty ones
/// dropped (`sed 's|.*/||' | grep -v '^$'`), as `$(...)` captures it.
pub fn secret_names(out: &[u8]) -> Vec<u8> {
    let mut v: Vec<u8> = Vec::new();
    for line in out.split(|&c| c == b'\n') {
        let name = match line.iter().rposition(|&c| c == b'/') {
            Some(i) => &line[i + 1..],
            None => line,
        };
        if name.is_empty() {
            continue;
        }
        v.extend_from_slice(name);
        v.push(b'\n');
    }
    sh::subst(v)
}

#[derive(Debug, PartialEq, Eq)]
enum AuthMode {
    /// Human account from gcp-identities.tsv (or explicit --account override).
    UserAccount(Vec<u8>),
    /// Service account row from gcp-identities.tsv impersonated by the active
    /// human gcloud login (`--impersonate-service-account=<sa>`).
    ImpersonateServiceAccount(Vec<u8>),
    /// Service account row with `CLOUDSDK_AUTH_ACCESS_TOKEN` already set
    /// (e.g. Pulumi ESC / cloud session); omit `--account` so gcloud uses it.
    AccessToken(Vec<u8>),
}

fn choose_auth_mode(
    mapped_account: &[u8],
    account_override: Option<&[u8]>,
    has_access_token: bool,
) -> AuthMode {
    if let Some(ov) = account_override {
        return AuthMode::UserAccount(ov.to_vec());
    }
    if is_service_account(mapped_account) {
        if has_access_token {
            AuthMode::AccessToken(mapped_account.to_vec())
        } else {
            AuthMode::ImpersonateServiceAccount(mapped_account.to_vec())
        }
    } else {
        AuthMode::UserAccount(mapped_account.to_vec())
    }
}

struct Gcloud {
    bin: Vec<u8>,
    auth: AuthMode,
    project: Vec<u8>,
}

impl Gcloud {
    fn identity_label(&self) -> &[u8] {
        match &self.auth {
            AuthMode::UserAccount(a)
            | AuthMode::ImpersonateServiceAccount(a)
            | AuthMode::AccessToken(a) => a,
        }
    }

    fn cmd(&self, args: &[&[u8]]) -> Command {
        let mut c = Command::new(sh::os(&self.bin));
        match &self.auth {
            AuthMode::UserAccount(a) => {
                c.arg(sh::os(&sh::cat(&[b"--account=", a])));
            }
            AuthMode::ImpersonateServiceAccount(sa) => {
                c.arg(sh::os(&sh::cat(&[b"--impersonate-service-account=", sa])));
            }
            AuthMode::AccessToken(_) => {}
        }
        c.arg(sh::os(&sh::cat(&[b"--project=", &self.project])));
        for a in args {
            c.arg(sh::os(a));
        }
        c
    }

    /// gc_checked, as its caller's `$(...)` sees it: stdout, or a fatal exit
    /// that surfaces gcloud's own stderr (a reauth error exits 0).
    fn checked(&self, args: &[&[u8]]) -> Result<Vec<u8>, Exit> {
        let ran = sh::capture(121, &mut self.cmd(args));
        if !ran.ok() || sh::grep_q_line_start(&ran.stderr, b"ERROR:") {
            let joined = args.join(&b' ');
            sh::err(&sh::cat(&[
                b"error: gcloud ",
                &joined,
                b" failed as ",
                self.identity_label(),
                b" on ",
                &self.project,
                b":\n",
            ]));
            sh::err(&sh::indent(&ran.stderr));
            match &self.auth {
                AuthMode::UserAccount(a) => {
                    if sh::grep_qi(&ran.stderr, &["reauth", "auth tokens", "credentials"]) {
                        sh::err(&sh::cat(&[
                            "  \u{2192} refresh the pinned identity:  gcloud auth login "
                                .as_bytes(),
                            a,
                            b"\n",
                        ]));
                    }
                }
                AuthMode::ImpersonateServiceAccount(_) => {
                    if sh::grep_qi(
                        &ran.stderr,
                        &[
                            "reauth",
                            "auth tokens",
                            "credentials",
                            "impersonate",
                            "PERMISSION_DENIED",
                        ],
                    ) {
                        sh::err(
                            "  \u{2192} ensure a human gcloud account is signed in (`gcloud auth login`),\n    or pass `--account <your-gcloud-email>` (e.g. james@vitruviansoftware.dev) to act directly.\n"
                                .as_bytes(),
                        );
                    }
                }
                AuthMode::AccessToken(_) => {
                    if sh::grep_qi(&ran.stderr, &["reauth", "auth tokens", "credentials"]) {
                        sh::err(
                            "  \u{2192} refresh CLOUDSDK_AUTH_ACCESS_TOKEN or unset it and pass `--account <your-gcloud-email>`.\n"
                                .as_bytes(),
                        );
                    }
                }
            }
            return Err(Exit(1));
        }
        Ok(sh::subst(ran.stdout))
    }

    /// version_count: the number of ENABLED versions, as text.
    fn version_count(&self, secret: &[u8]) -> Result<Vec<u8>, Exit> {
        let out = self.checked(&[
            b"secrets",
            b"versions",
            b"list",
            secret,
            b"--filter=state:ENABLED",
            b"--format=value(name)",
        ])?;
        Ok(count_lines(&out).to_string().into_bytes())
    }

    fn all_secrets(&self) -> Result<Vec<u8>, Exit> {
        let out = self.checked(&[b"secrets", b"list", b"--format=value(name)"])?;
        Ok(secret_names(&out))
    }
}

/// `IFS= read -rs value` from stdin: terminal echo off while reading when
/// stdin is a terminal.
fn read_hidden() -> Vec<u8> {
    let tty = if sh::stdin_is_tty() {
        std::fs::File::open("/dev/stdin").ok()
    } else {
        None
    };
    sh::with_echo_off(tty.as_ref(), sh::read_stdin_line).0
}

fn body(args: &[Vec<u8>]) -> Result<(), Exit> {
    let gcloud_bin = sh::env_or("GCLOUD_BIN", b"gcloud");

    let mut it = args.iter();
    let sub = it.next().cloned().unwrap_or_default();
    if sub.is_empty() {
        return Err(die(
            b"internal: no subcommand (the sh_binary target bakes it)",
        ));
    }
    let infra = it.next().cloned().unwrap_or_default();
    if infra.is_empty() {
        sh::err(USAGE.as_bytes());
        return Err(Exit(2));
    }
    let mut force = false;
    let mut account_override: Option<Vec<u8>> = None;
    let mut from_file: Option<Vec<u8>> = None;
    let mut names: Vec<Vec<u8>> = Vec::new();
    while let Some(a) = it.next() {
        if a == b"--force" {
            force = true;
        } else if a == b"--account" {
            let Some(v) = it.next() else {
                return Err(die(b"--account requires an email argument"));
            };
            account_override = Some(v.clone());
        } else if let Some(v) = a.strip_prefix(b"--account=") {
            if v.is_empty() {
                return Err(die(b"--account requires a non-empty email"));
            }
            account_override = Some(v.to_vec());
        } else if a == b"--from-file" {
            let Some(v) = it.next() else {
                return Err(die(b"--from-file requires a path argument"));
            };
            from_file = Some(v.clone());
        } else if let Some(v) = a.strip_prefix(b"--from-file=") {
            if v.is_empty() {
                return Err(die(b"--from-file requires a non-empty path"));
            }
            from_file = Some(v.to_vec());
        } else if a.starts_with(b"-") {
            return Err(die(&sh::cat(&[b"unknown flag: ", a])));
        } else {
            names.push(a.clone());
        }
    }

    if from_file.is_some() && sub.as_slice() != b"seed" {
        return Err(die(b"--from-file is only valid with `seed`"));
    }
    if from_file.is_some() && names.len() != 1 {
        return Err(die(
            b"--from-file requires exactly one SECRET_NAME (cannot seed multiple secrets from one file)",
        ));
    }

    let ws = workspace();
    let id_map = sh::env_or(
        "GCP_IDENTITY_MAP",
        &sh::cat(&[&ws, b"/infrastructure/gcp-identities.tsv"]),
    );
    if !sh::is_file(&id_map) {
        return Err(die(&sh::cat(&[b"identity map not found: ", &id_map])));
    }
    let (account, project) = resolve_identity(&id_map, &infra);
    let map_name = sh::basename(&id_map);
    if account.is_empty() {
        return Err(die(&sh::cat(&[
            &infra,
            " is not listed in ".as_bytes(),
            &map_name,
            " \u{2014} add it (account + project) before seeding secrets".as_bytes(),
        ])));
    }
    if project.is_empty() || project == b"-" {
        return Err(die(&sh::cat(&[
            &infra,
            b" has no project pinned in ",
            &map_name,
            b" (found '-'); secrets need a concrete project",
        ])));
    }
    let auth = choose_auth_mode(
        &account,
        account_override.as_deref(),
        sh::env_set_nonempty("CLOUDSDK_AUTH_ACCESS_TOKEN"),
    );
    let mode_note: &[u8] = match &auth {
        AuthMode::UserAccount(_) => b"",
        AuthMode::ImpersonateServiceAccount(_) => b" (impersonated)",
        AuthMode::AccessToken(_) => b" (via CLOUDSDK_AUTH_ACCESS_TOKEN)",
    };
    let gc = Gcloud {
        bin: gcloud_bin,
        auth,
        project: project.clone(),
    };
    sh::err(&sh::cat(&[
        "\u{2192} GCP identity: ".as_bytes(),
        gc.identity_label(),
        mode_note,
        b"   project: ",
        &project,
        b"   (",
        &infra,
        b")\n",
    ]));

    match sub.as_slice() {
        b"status" => {
            let secrets = gc.all_secrets()?;
            sh::out(&sh::cat(&[
                &sh::pad_right(b"SECRET", 32),
                b" ENABLED VERSIONS\n",
            ]));
            let mut unseeded = 0;
            for line in sh::lines(&secrets) {
                let s = sh::read_trim(&line);
                if s.is_empty() {
                    continue;
                }
                let n = gc.version_count(&s)?;
                let note: &[u8] = if n == b"0" {
                    b"   <- needs a value"
                } else {
                    b""
                };
                sh::out(&sh::cat(&[&sh::pad_right(&s, 32), b" ", &n, note, b"\n"]));
                if n == b"0" {
                    unseeded += 1;
                }
            }
            if unseeded > 0 {
                sh::err(&sh::cat(&[
                    b"\n",
                    format!(
                        "{} secret(s) have no value yet. Seed them with:\n",
                        unseeded
                    )
                    .as_bytes(),
                    b"  bazel run //tools/gcp-secrets:seed -- ",
                    &infra,
                    b"\n",
                ]));
            }
        }
        b"seed" => {
            if names.is_empty() {
                let discovered = gc.all_secrets()?;
                for line in sh::lines(&discovered) {
                    let s = sh::read_trim(&line);
                    if !s.is_empty() {
                        names.push(s);
                    }
                }
                if names.is_empty() {
                    return Err(die(&sh::cat(&[
                        b"no secrets found in ",
                        &project,
                        " \u{2014} has the stack been applied?".as_bytes(),
                    ])));
                }
            }
            let (mut seeded, mut skipped) = (0, 0);
            for s in &names {
                let n = gc.version_count(s)?;
                if n != b"0" && !force {
                    sh::out(&sh::cat(&[
                        b"  ",
                        s,
                        b": already has ",
                        &n,
                        " version(s) \u{2014} skipping (use --force to rotate)\n".as_bytes(),
                    ]));
                    skipped += 1;
                    continue;
                }
                let mut value = if let Some(ref f) = from_file {
                    let path = resolve_user_path(f);
                    std::fs::read(&path).map_err(|e| {
                        die(format!("cannot read --from-file {}: {e}", path.display()).as_bytes())
                    })?
                } else {
                    sh::err(&sh::cat(&[
                        b"value for ",
                        s,
                        b" (input hidden, empty to skip): ",
                    ]));
                    let v = read_hidden();
                    sh::err(b"\n");
                    v
                };
                if value.is_empty() {
                    sh::out(&sh::cat(&[b"  ", s, b": skipped (no value entered)\n"]));
                    skipped += 1;
                    continue;
                }
                let mut c = gc.cmd(&[b"secrets", b"versions", b"add", s, b"--data-file=-"]);
                c.stdout(Stdio::null()).stderr(Stdio::null());
                let st = sh::status_with_input(231, &mut c, &value, true);
                // The value is not kept a moment longer than the call.
                value.iter_mut().for_each(|b| *b = 0);
                if st == 0 {
                    sh::out(&sh::cat(&[b"  ", s, ": seeded \u{2705}\n".as_bytes()]));
                    seeded += 1;
                } else {
                    return Err(die(&sh::cat(&[
                        s,
                        b": failed to add a version (identity ",
                        gc.identity_label(),
                        b" may lack secretmanager.versions.add on ",
                        &project,
                        b")",
                    ])));
                }
            }
            sh::out(format!("\nseeded {}, skipped {}\n", seeded, skipped).as_bytes());
        }
        _ => {
            return Err(die(&sh::cat(&[
                b"unknown subcommand '",
                &sub,
                b"' (expected: status, seed)",
            ])));
        }
    }
    Ok(())
}

/// The whole tool; the process exit code.
pub fn run(args: &[Vec<u8>]) -> i32 {
    match body(args) {
        Ok(()) => 0,
        Err(Exit(c)) => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_identity_reads_the_map_in_process() {
        let base = std::env::var("TEST_TMPDIR").unwrap_or_else(|_| "/tmp".into());
        let map = format!("{}/ids-{}.tsv", base, std::process::id());
        std::fs::write(
            &map,
            "# comment\napps/suites/vitruvian-tabs/infra/build  sa@p.iam.gserviceaccount.com  prj-p  purpose text\n-  x@y  -  ref\n",
        )
        .unwrap();
        assert_eq!(
            resolve_identity(map.as_bytes(), b"apps/suites/vitruvian-tabs/infra/build"),
            (b"sa@p.iam.gserviceaccount.com".to_vec(), b"prj-p".to_vec())
        );
        assert_eq!(resolve_identity(map.as_bytes(), b"other"), (vec![], vec![]));
        assert_eq!(resolve_identity(map.as_bytes(), b"-"), (vec![], vec![]));
        assert_eq!(
            resolve_identity(b"/nonexistent/ids.tsv", b"x"),
            (vec![], vec![])
        );
    }

    #[test]
    fn counts_non_empty_lines() {
        assert_eq!(count_lines(b""), 0);
        assert_eq!(count_lines(b"a/versions/1"), 1);
        assert_eq!(count_lines(b"a\n\nb"), 2);
    }

    #[test]
    fn names_are_last_segments() {
        assert_eq!(
            secret_names(b"projects/p/secrets/ALPHA\nprojects/p/secrets/BETA"),
            b"ALPHA\nBETA"
        );
        assert_eq!(secret_names(b"PLAIN\nends/with/\n\n"), b"PLAIN");
        assert_eq!(secret_names(b""), b"");
    }

    #[test]
    fn service_account_detection_and_gcloud_flags() {
        let sa = b"sa-tabula-build@prj-c-bu2-infra-pipeline-3d09.iam.gserviceaccount.com";
        let human = b"james@vitruviansoftware.dev";
        assert!(is_service_account(sa));
        assert!(!is_service_account(human));

        // Human account row -> --account=<human>
        let gc = Gcloud {
            bin: b"gcloud".to_vec(),
            auth: choose_auth_mode(human, None, false),
            project: b"prj-p".to_vec(),
        };
        let argv: Vec<String> = gc
            .cmd(&[b"secrets", b"list"])
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            argv,
            vec![
                "--account=james@vitruviansoftware.dev",
                "--project=prj-p",
                "secrets",
                "list"
            ]
        );

        // Service account row without override or access token -> --impersonate-service-account=<sa>
        let gc = Gcloud {
            bin: b"gcloud".to_vec(),
            auth: choose_auth_mode(sa, None, false),
            project: b"prj-p".to_vec(),
        };
        let argv: Vec<String> = gc
            .cmd(&[b"secrets", b"list"])
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            argv,
            vec![
                "--impersonate-service-account=sa-tabula-build@prj-c-bu2-infra-pipeline-3d09.iam.gserviceaccount.com",
                "--project=prj-p",
                "secrets",
                "list"
            ]
        );

        // Service account row with --account override -> --account=<override>
        let gc = Gcloud {
            bin: b"gcloud".to_vec(),
            auth: choose_auth_mode(sa, Some(human), false),
            project: b"prj-p".to_vec(),
        };
        let argv: Vec<String> = gc
            .cmd(&[b"secrets", b"list"])
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            argv,
            vec![
                "--account=james@vitruviansoftware.dev",
                "--project=prj-p",
                "secrets",
                "list"
            ]
        );

        // Service account row with CLOUDSDK_AUTH_ACCESS_TOKEN -> no --account or --impersonate
        let gc = Gcloud {
            bin: b"gcloud".to_vec(),
            auth: choose_auth_mode(sa, None, true),
            project: b"prj-p".to_vec(),
        };
        let argv: Vec<String> = gc
            .cmd(&[b"secrets", b"list"])
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(argv, vec!["--project=prj-p", "secrets", "list"]);
    }

    #[test]
    fn from_file_requires_single_secret_name_and_seed_subcommand() {
        let err_status = body(&[
            b"status".to_vec(),
            b"apps/suites/vitruvian-tabs/infra/build".to_vec(),
            b"--from-file".to_vec(),
            b"/tmp/x".to_vec(),
        ]);
        assert!(err_status.is_err());

        let err_zero = body(&[
            b"seed".to_vec(),
            b"apps/suites/vitruvian-tabs/infra/build".to_vec(),
            b"--from-file".to_vec(),
            b"/tmp/x".to_vec(),
        ]);
        assert!(err_zero.is_err());

        let err_two = body(&[
            b"seed".to_vec(),
            b"apps/suites/vitruvian-tabs/infra/build".to_vec(),
            b"--from-file=/tmp/x".to_vec(),
            b"ONE".to_vec(),
            b"TWO".to_vec(),
        ]);
        assert!(err_two.is_err());
    }
}
