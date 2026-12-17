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

//! The install, run against fake `launchctl`, `codesign`, `security`,
//! `plutil` and `node` in a temporary home. Each fake appends its name and
//! arguments to `calls.log`.

use super::*;
use crate::layout::{fake_package, rg_platform, test_dir};

/// A temp folder outside Bazel's output base: `node` there passes the
/// stable-node check, which refuses anything under an output base (where
/// `TEST_TMPDIR` is).
fn outside_dir(name: &str) -> PathBuf {
    let d = PathBuf::from("/tmp").join(format!("vrelay-install-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;
use vitruvian_relay_connector::bridge::{locate_from, BridgeCommand};

const TEMPLATE: &str = include_str!("../com.vitruvian.vrelay.plist");
const UPDATE_TEMPLATE: &str = include_str!("../com.vitruvian.vrelay.update.plist");
const LISTING: &str = "  1) 0123456789ABCDEF0123456789ABCDEF01234567 \"Apple Development: Someone (AAAAAAAAAA)\"\n  2) FEDCBA9876543210FEDCBA9876543210FEDCBA98 \"Developer ID Application: Some One (TEAM123456)\"\n     2 valid identities found\n";
const NO_IDENTITY: &str = "     0 valid identities found\n";
const UID: u32 = 501;

/// Removes a folder when dropped.
struct Rm(PathBuf);

impl Drop for Rm {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct World {
    t: PathBuf,
    home: PathBuf,
    install: Install,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.t);
    }
}

impl World {
    fn calls(&self) -> String {
        std::fs::read_to_string(self.t.join("calls.log")).unwrap_or_default()
    }
    fn run(&self) -> (Result<()>, String) {
        let mut out = Vec::new();
        let r = install(&self.install, &mut out);
        (r, String::from_utf8(out).unwrap())
    }
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A home, the inputs in a fake runfiles tree, and fakes for every command.
/// `listing` is what `security find-identity` prints; `node_version` and
/// `probe_exit` are what the fake `node` answers.
fn world(name: &str, listing: &str, node_version: &str, probe_exit: i32) -> World {
    let t = outside_dir(name);
    let home = t.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let log = t.join("calls.log");
    let log = log.display();
    let bin = t.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let logs_dir = home.join(LOG_REL);
    // launchctl: `print` succeeds while loaded; bootstrap refuses to load
    // unless the log folder already exists (launchd never makes it).
    let loaded = t.join("loaded");
    script(
        &bin.join("launchctl"),
        &format!(
            r#"echo "launchctl $*" >> {log}
case "$1" in
  print) case "$2" in
    *.update) [ -e {t}/loaded-update ] ;;
    *) [ -e {loaded} ] || [ -e {t}/stuck ] ;;
  esac ;;
  bootout) case "$2" in
    *.update) rm -f {t}/loaded-update ;;
    *) if [ -e {t}/slow-bootout ]; then ( sleep 0.7; rm -f {loaded} ) >/dev/null 2>&1 & else rm -f {loaded}; fi
       # Between staging and moving in: the staged plist goes missing, so
       # moving it into place fails.
       [ -e {t}/lose-staged-plist ] && rm -f "{staged_plist}" ;;
  esac ;;
  enable) rm -f {t}/disabled ;;
  bootstrap)
    case "$3" in *.update.plist)
      [ -e {t}/fail-update-bootstrap ] && {{ echo "update agent refused" >&2; exit 5; }}
      touch {t}/loaded-update; exit 0 ;;
    esac
    [ -d {logs} ] || {{ echo "no log folder" >&2; exit 5; }}
    [ -e {t}/disabled ] && {{ echo "Service is disabled" >&2; exit 119; }}
    [ -e {t}/fail-bootstrap ] && {{ echo "Input/output error" >&2; exit 5; }}
    [ -e {t}/fail-bootstrap-once ] && {{ rm -f {t}/fail-bootstrap-once; echo "Input/output error" >&2; exit 5; }}
    [ -e {t}/break-rg ] && find {share} -path '*/bin/rg' -exec rm {{}} +
    touch {loaded} ;;
  *) exit 0 ;;
esac"#,
            loaded = loaded.display(),
            logs = logs_dir.display(),
            t = t.display(),
            share = home.join(SHARE_REL).join("node_modules").display(),
            staged_plist = home
                .join(SHARE_REL)
                .join(format!("{LABEL}.plist.new"))
                .display()
        ),
    );
    script(
        &bin.join("codesign"),
        // Signing (`--force`) fails while `sign-failures` counts down.
        &format!(
            r#"echo "codesign $*" >> {log}
if [ "$1" = "--force" ] && [ -s {t}/sign-failures ]; then
  n=$(cat {t}/sign-failures); echo $((n - 1)) > {t}/sign-failures
  [ "$n" -gt 0 ] && {{ echo "timestamp service unavailable" >&2; exit 1; }}
fi
if [ "$1" = "--verify" ] && [ -e {t}/unsigned-bin ]; then
  echo "code object is not signed at all" >&2; exit 1
fi
# A plain verification passes; the Developer ID requirement (-R) can fail.
case "$3" in -R=*) [ -e {t}/fails-requirement ] && {{ echo "code failed to satisfy specified code requirement(s)" >&2; exit 3; }} ;; esac
# Only the app (a path ending .app) fails it.
case "$3:$4" in -R=*:*.app) [ -e {t}/app-fails-requirement ] && {{ echo "app failed to satisfy specified code requirement(s)" >&2; exit 3; }} ;; esac
if [ "$1" = "-dvv" ]; then
  if [ -e {t}/adhoc ]; then
    printf 'Signature=adhoc\nTeamIdentifier=not set\n' >&2
  elif [ -e {t}/dev-cert ]; then
    printf 'Authority=Apple Development: Some One (AAAAAAAAAA)\nTeamIdentifier=AAAAAAAAAA\n' >&2
  else
    printf 'Authority=Developer ID Application: Some One (TEAM123456)\nAuthority=Developer ID Certification Authority\nTeamIdentifier=TEAM123456\n' >&2
  fi
fi
exit 0"#,
            t = t.display()
        ),
    );
    std::fs::write(t.join("listing"), listing).unwrap();
    script(
        &bin.join("security"),
        &format!(
            r#"echo "security $*" >> {log}; cat {}"#,
            t.join("listing").display()
        ),
    );
    script(
        &bin.join("plutil"),
        &format!(
            r#"echo "plutil $*" >> {log}; [ ! -e {t}/fail-plutil ] || {{ echo "bad plist"; exit 1; }}"#,
            t = t.display()
        ),
    );
    script(
        &bin.join("node"),
        &format!(
            r#"if [ "$1" = "--version" ]; then echo {node_version}; exit 0; fi
if [ "$1" = "-p" ]; then echo "$0"; exit 0; fi
echo "node $1 $2" >> {log}
echo /found/rg
exit {probe_exit}"#
        ),
    );
    let runfiles = t.join("runfiles");
    let vrelay = runfiles.join(RUNFILES_VRELAY);
    std::fs::create_dir_all(vrelay.parent().unwrap()).unwrap();
    // `vrelay agents install|uninstall`, as the install runs it: it logs how
    // it was run (and as whom), prints one line, and fails or hangs on cue.
    script(
        &vrelay,
        &format!(
            r#"case "$1" in
  agents)
    echo "vrelay $* HOME=$HOME" >> {log}
    [ -e {t}/agents-hang ] && exec sleep 30
    [ -e {t}/agents-fail ] && {{ echo "claude exploded" >&2; exit 1; }}
    [ -e {t}/agents-fail-table ] && {{ echo "  OpenCode  failed  /home/x/opencode.jsonc could not be read (unexpected end of file); Fix that file"; echo "1 of 5 agents failed; see above" >&2; exit 1; }}
    echo "  Claude Code  installed  stub line" ;;
  *) echo vrelay ;;
esac"#,
            t = t.display()
        ),
    );
    fake_package(
        &runfiles.join(RUNFILES_NODE_MODULES),
        &rg_platform().unwrap(),
    );
    let plist = runfiles.join(RUNFILES_PLIST);
    std::fs::create_dir_all(plist.parent().unwrap()).unwrap();
    std::fs::write(&plist, TEMPLATE).unwrap();
    let update_plist = runfiles.join(RUNFILES_UPDATE_PLIST);
    std::fs::write(&update_plist, UPDATE_TEMPLATE).unwrap();
    let install = Install {
        home: home.clone(),
        state_dir: t.join("state"),
        uid: UID,
        inputs: Inputs::from_runfiles(&[runfiles]).unwrap(),
        tools: Tools {
            launchctl: bin.join("launchctl"),
            codesign: bin.join("codesign"),
            security: bin.join("security"),
            plutil: bin.join("plutil"),
        },
        node: bin.join("node"),
        unsigned: false,
        from_release: false,
        payload: None,
        updating: false,
        workspace: None,
        timing: Timing {
            bootout_wait: Some(Duration::from_millis(400)),
            exit_margin: Duration::ZERO,
            lock_wait: Duration::from_millis(300),
            sign_backoff: Duration::from_millis(10),
            agents_wait: Duration::from_secs(30),
        },
    };
    World { t, home, install }
}

fn ok_world(name: &str) -> World {
    world(name, LISTING, "v22.12.0", 0)
}

#[test]
fn render_plist_fills_paths_and_args() {
    let p = render_plist(
        TEMPLATE,
        Path::new("/Users/a&b/.local/share/vrelay/vrelay"),
        &["run"],
        Path::new("/Users/a&b/Library/Logs/vrelay/vrelay.log"),
        "/opt/homebrew/bin:/usr/bin:/bin",
    );
    assert!(!p.contains("__"), "{p}");
    assert!(p.contains("<string>com.vitruvian.vrelay</string>"), "{p}");
    assert!(
        p.contains(
            "<string>/Users/a&amp;b/.local/share/vrelay/vrelay</string>\n\t\t<string>run</string>"
        ),
        "{p}"
    );
    assert_eq!(
        p.matches("<string>/Users/a&amp;b/Library/Logs/vrelay/vrelay.log</string>")
            .count(),
        2,
        "{p}"
    );
    assert!(p.contains("<key>KeepAlive</key>\n\t<true/>"), "{p}");
    assert!(p.contains("<key>RunAtLoad</key>\n\t<true/>"), "{p}");
}

#[test]
fn plist_path_includes_node_dir() {
    let path = plist_path_env(Path::new(
        "/Users/a/.local/share/mise/installs/node/22.12.0/bin/node",
    ))
    .unwrap();
    assert_eq!(
        path,
        "/Users/a/.local/share/mise/installs/node/22.12.0/bin:/usr/bin:/bin"
    );
    let p = render_plist(TEMPLATE, Path::new("/b"), &["run"], Path::new("/l"), &path);
    assert!(
        p.contains(&format!(
            "<key>EnvironmentVariables</key>\n\t<dict>\n\t\t<key>PATH</key>\n\t\t<string>{path}</string>"
        )),
        "{p}"
    );
    // A node in /usr/bin is not listed twice.
    assert_eq!(
        plist_path_env(Path::new("/usr/bin/node")).unwrap(),
        "/usr/bin:/bin"
    );
    // A colon would split PATH.
    let err = plist_path_env(Path::new("/opt/a:b/bin/node")).unwrap_err();
    assert!(err.contains(':'), "{err}");
}

#[test]
fn identity_is_the_first_developer_id_application() {
    let id = developer_id_identity(LISTING).unwrap();
    assert_eq!(id.hash, "FEDCBA9876543210FEDCBA9876543210FEDCBA98");
    assert_eq!(id.name, "Developer ID Application: Some One (TEAM123456)");
    assert_eq!(developer_id_identity(NO_IDENTITY), None);
    assert_eq!(developer_id_identity(""), None);
}

#[test]
fn install_fails_without_identity() {
    let w = world("no-identity", NO_IDENTITY, "v22.12.0", 0);
    let (r, _) = w.run();
    let err = r.unwrap_err();
    assert!(err.contains("Developer ID Application"), "{err}");
    assert!(err.contains("--unsigned"), "{err}");
    // It stopped before touching anything.
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
    assert!(!w.calls().contains("\ncodesign "), "{}", w.calls());
    assert!(!w.calls().starts_with("codesign "), "{}", w.calls());
    assert!(!w.home.join(SHARE_REL).exists());
    assert!(!Paths::for_home(&w.home).plist.exists());
}

#[test]
fn install_creates_log_dir() {
    let w = ok_world("log-dir");
    let (r, out) = w.run();
    r.unwrap();
    let logs = w.home.join(LOG_REL);
    let mode = std::fs::metadata(&logs).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    // The fake launchctl refuses to bootstrap without it, so it was there
    // first.
    assert!(
        w.calls()
            .contains(&format!("launchctl bootstrap gui/{UID} ")),
        "{}",
        w.calls()
    );
    assert!(out.contains("Installed"), "{out}");
    // Final review I5: how to pause, and that an edit needs a reload.
    for needle in [
        "vrelay pause",
        "vrelay resume",
        "vrelay reload",
        "rules.toml",
    ] {
        assert!(out.contains(needle), "{needle}: {out}");
    }
}

#[test]
fn install_tightens_an_existing_log_dir() {
    let w = ok_world("log-dir-loose");
    let logs = w.home.join(LOG_REL);
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::set_permissions(&logs, std::fs::Permissions::from_mode(0o755)).unwrap();
    w.run().0.unwrap();
    let mode = std::fs::metadata(&logs).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
}

#[test]
fn unsigned_flag_skips_signing_with_warning() {
    let mut w = world("unsigned", NO_IDENTITY, "v22.12.0", 0);
    w.install.unsigned = true;
    let (r, out) = w.run();
    r.unwrap();
    // No Developer ID signing: the app gets an ad hoc signature only.
    let calls = w.calls();
    let signs: Vec<&str> = calls
        .lines()
        .filter(|l| l.starts_with("codesign --force"))
        .collect();
    assert!(
        !signs.is_empty()
            && signs
                .iter()
                .all(|l| l.starts_with("codesign --force --sign - ")),
        "{}",
        w.calls()
    );
    assert!(!w.calls().contains("security"), "{}", w.calls());
    assert!(
        out.contains("warning:") && out.contains("unsigned"),
        "{out}"
    );
    assert!(Paths::for_home(&w.home).bin.is_file());
}

#[test]
fn install_signs_and_loads_in_order() {
    let w = ok_world("order");
    let (r, out) = w.run();
    r.unwrap();
    let p = Paths::for_home(&w.home);
    let calls = w.calls();
    let lines: Vec<&str> = calls.lines().collect();
    let pos = |needle: &str| {
        lines
            .iter()
            .position(|l| l.starts_with(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in {calls}"))
    };
    let sign = pos("codesign --force");
    // The app is signed as a bundle: its identifier is its CFBundleIdentifier
    // (dev.vitruvian.vrelay), as the release signs it.
    assert!(
        lines[sign].ends_with("/Vitruvian Desktop Relay.app")
            && !lines[sign].contains("--identifier")
            && lines[sign].contains("--sign FEDCBA9876543210FEDCBA9876543210FEDCBA98")
            && lines[sign].contains("--options runtime")
            && lines[sign].contains("--timestamp")
            && lines[sign].contains(" --entitlements ")
            && lines[sign].contains("--strip-disallowed-xattrs"),
        "{}",
        lines[sign]
    );
    let verify = pos("codesign --verify");
    let probe = pos("node --input-type=module");
    let bootout = pos(&format!("launchctl bootout gui/{UID}/com.vitruvian.vrelay"));
    let bootstrap = pos(&format!(
        "launchctl bootstrap gui/{UID} {}",
        p.plist.display()
    ));
    let enable = pos(&format!("launchctl enable gui/{UID}/com.vitruvian.vrelay"));
    let lint = pos("plutil -lint");
    // Everything that can fail (signing, the search check, the plist lint)
    // runs before the running agent is stopped. Enable comes before
    // bootstrap, so a service someone disabled can load again.
    assert!(sign < verify && verify < bootout, "{calls}");
    assert!(probe < bootout && lint < bootout, "{calls}");
    assert!(bootout < enable && enable < bootstrap, "{calls}");
    assert!(out.contains("Developer ID Application: Some One"), "{out}");
    let plist = std::fs::read_to_string(&p.plist).unwrap();
    assert!(
        plist.contains(&format!("<string>{}</string>", p.app_bin.display())),
        "{plist}"
    );
    let node_dir = w.install.node.parent().unwrap().display().to_string();
    assert!(
        plist.contains(&format!("<string>{node_dir}:/usr/bin:/bin</string>")),
        "{plist}"
    );
    assert!(
        plist.contains(&format!("<string>{}</string>", p.log.display())),
        "{plist}"
    );
}

#[test]
fn install_writes_a_bridge_json_that_vrelay_reads() {
    let w = ok_world("bridge-json");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    let cmd = locate_from(&w.home, false, &[], None).unwrap();
    assert_eq!(
        cmd,
        BridgeCommand {
            node: w.install.node.clone(),
            entry: p.entry.clone(),
        }
    );
    assert!(cmd.entry.is_file());
    // The search binary is in the installed copy.
    assert!(crate::layout::find_rg(&p.node_modules, &rg_platform().unwrap()).is_ok());
    assert!(p.bin.is_file());
    let mode = std::fs::metadata(&p.bin).unwrap().permissions().mode();
    assert_eq!(mode & 0o111, 0o111);
}

#[test]
fn reinstall_replaces_the_package() {
    let w = ok_world("reinstall");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    std::fs::write(p.node_modules.join("stale"), "x").unwrap();
    w.run().0.unwrap();
    assert!(!p.node_modules.join("stale").exists());
    assert!(p.entry.is_file());
    // Nothing staged is left behind.
    let names: Vec<_> = std::fs::read_dir(&p.share)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    let mut names = names;
    names.sort();
    assert_eq!(names, NEW_LAYOUT);
}

#[test]
fn install_fails_when_search_cannot_run() {
    let w = world("probe-fails", LISTING, "v22.12.0", 1);
    let err = w.run().0.unwrap_err();
    assert!(err.contains("ripgrep"), "{err}");
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
    assert!(!Paths::for_home(&w.home).plist.exists());
}

#[test]
fn install_fails_when_the_package_has_no_rg() {
    let w = ok_world("no-rg");
    let rg =
        crate::layout::find_rg(&w.install.inputs.node_modules, &rg_platform().unwrap()).unwrap();
    std::fs::remove_file(rg).unwrap();
    let err = w.run().0.unwrap_err();
    assert!(err.contains("@vscode/ripgrep-"), "{err}");
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
}

#[test]
fn install_fails_on_old_node() {
    let w = world("old-node", LISTING, "v20.11.0", 0);
    let err = w.run().0.unwrap_err();
    assert!(err.contains("22.12"), "{err}");
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
}

#[test]
fn install_warns_about_rules_with_a_command_that_never_matches() {
    let w = ok_world("rules-warn");
    let state = w.home.join("Library/Application Support/vrelay");
    std::fs::create_dir_all(&state).unwrap();
    let rules = "hidden = []\nno_prompt = []\nno_prompt_commands = [\"git status; rm x\"]\n";
    std::fs::write(state.join("rules.toml"), rules).unwrap();
    let (r, out) = w.run();
    r.unwrap();
    assert!(
        out.contains("warning:") && out.contains("git status; rm x"),
        "{out}"
    );
    assert_eq!(
        std::fs::read_to_string(state.join("rules.toml")).unwrap(),
        rules
    );
    // No rules file: no warning, nothing written.
    let w = ok_world("rules-none");
    let (r, out) = w.run();
    r.unwrap();
    assert!(
        !out.lines()
            .any(|l| l.starts_with("warning:") && l.contains("rules.toml")),
        "{out}"
    );
    assert!(!w
        .home
        .join("Library/Application Support/vrelay/rules.toml")
        .exists());
}

#[test]
fn uninstall_removes_agent_and_files_but_keeps_sign_in() {
    let w = ok_world("uninstall");
    w.run().0.unwrap();
    let state = w.home.join("Library/Application Support/vrelay");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("token.json"), "{}").unwrap();
    let mut out = Vec::new();
    uninstall(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &mut out,
    )
    .unwrap();
    let p = Paths::for_home(&w.home);
    assert!(!p.plist.exists());
    assert!(!p.share.exists());
    assert!(state.join("token.json").exists());
    assert!(p.log_dir.exists());
    assert!(w
        .calls()
        .contains(&format!("launchctl bootout gui/{UID}/com.vitruvian.vrelay")));
    // Again: nothing left to do, and that is fine.
    uninstall(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &mut Vec::new(),
    )
    .unwrap();
}

#[test]
fn inputs_come_from_the_runfiles() {
    let t = test_dir("inputs");
    let err = Inputs::from_runfiles(&[t.join("nowhere")]).unwrap_err();
    assert!(
        err.contains("bazel run //apps/suites/vitruvian-relay/connector/scripts:install"),
        "{err}"
    );
}

#[test]
fn node_must_be_absolute_and_new_enough() {
    let t = outside_dir("resolve-node");
    let _rm = Rm(t.clone());
    let bin = t.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    script(&bin.join("node"), "echo v22.12.0");
    let path = format!("/nonexistent:{}", bin.display());
    assert_eq!(
        resolve_node(None, Some(&path), None).unwrap(),
        bin.join("node")
    );
    assert_eq!(
        resolve_node(Some(&bin.join("node")), Some("/nonexistent"), None).unwrap(),
        bin.join("node")
    );
    let err = resolve_node(None, Some("/nonexistent"), None).unwrap_err();
    assert!(err.contains("22.12") && err.contains("--node"), "{err}");
    let err = resolve_node(Some(Path::new("bin/node")), None, None).unwrap_err();
    assert!(err.contains("absolute"), "{err}");
    script(&bin.join("node"), "echo v18.0.0");
    assert!(resolve_node(None, Some(&path), None)
        .unwrap_err()
        .contains("22.12"));
}

#[test]
fn render_plist_substitutes_in_one_pass() {
    // A home whose name holds placeholder text keeps it, escaped as text.
    let p = render_plist(
        TEMPLATE,
        Path::new("/Users/__LOG__&__PATH__/vrelay"),
        &["__BIN__"],
        Path::new("/l/vrelay.log"),
        "/n:/usr/bin:/bin",
    );
    assert!(
        p.contains(
            "<string>/Users/__LOG__&amp;__PATH__/vrelay</string>\n\t\t<string>__BIN__</string>"
        ),
        "{p}"
    );
    assert_eq!(
        p.matches("<string>/l/vrelay.log</string>").count(),
        2,
        "{p}"
    );
    assert!(p.contains("<string>/n:/usr/bin:/bin</string>"), "{p}");
}

/// A fake `node` that answers 22.21.1; `-p` prints `exec_path` (what
/// `process.execPath` would say; default: the script itself).
fn fake_node(dir: &Path, exec_path: Option<&Path>) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let node = dir.join("node");
    let exec = exec_path.map_or("$0".to_string(), |p| p.display().to_string());
    script(
        &node,
        &format!(r#"[ "$1" = "-p" ] && {{ echo "{exec}"; exit 0; }}; echo v22.21.1"#),
    );
    node
}

#[test]
fn a_node_in_a_bazel_tree_is_passed_over_for_a_stable_one() {
    let t = outside_dir("node-bazel-out");
    let _rm = Rm(t.clone());
    // The repo's bazel_env node: a launcher under bazel-out.
    let bazel = fake_node(
        &t.join("ws/bazel-out/bazel_env-opt/bin/tools/bazel_env/bin"),
        None,
    );
    // A launcher outside that runs a node in Bazel's output base.
    let ob = t.join("output_base");
    std::fs::create_dir_all(ob.join("execroot")).unwrap();
    std::fs::create_dir_all(ob.join("external/nodejs/bin")).unwrap();
    std::fs::write(ob.join("DO_NOT_BUILD_HERE"), "").unwrap();
    let shim = fake_node(
        &t.join("shim/bin"),
        Some(&ob.join("external/nodejs/bin/node")),
    );
    // One in the checkout itself.
    let ws = t.join("ws");
    let in_ws = fake_node(&ws.join("tools/bin"), None);
    let stable = fake_node(&t.join("opt/homebrew/bin"), None);
    let path = [&bazel, &shim, &in_ws, &stable]
        .iter()
        .map(|n| n.parent().unwrap().display().to_string())
        .collect::<Vec<_>>()
        .join(":");
    assert_eq!(resolve_node(None, Some(&path), Some(&ws)).unwrap(), stable);
}

#[test]
fn only_bazel_nodes_is_an_error_that_says_to_pass_node() {
    let t = outside_dir("node-bazel-only");
    let _rm = Rm(t.clone());
    let bazel = fake_node(&t.join("ws/bazel-out/k8-opt/bin"), None);
    let path = bazel.parent().unwrap().display().to_string();
    let err = resolve_node(None, Some(&path), None).unwrap_err();
    for want in ["--node", "bazel-out", "Homebrew", "mise"] {
        assert!(err.contains(want), "{want}: {err}");
    }
    // Named with --node, it is refused too.
    let err = resolve_node(Some(&bazel), None, None).unwrap_err();
    assert!(err.contains("--node") && err.contains("bazel-out"), "{err}");
}

#[test]
fn install_refuses_a_node_in_a_bazel_tree() {
    let mut w = ok_world("install-bazel-node");
    w.install.node = fake_node(&w.t.join("bazel-out/bin"), None);
    let err = w.run().0.unwrap_err();
    assert!(err.contains("bazel-out"), "{err}");
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
}

#[test]
fn a_failing_check_leaves_the_running_agent_alone() {
    let w = ok_world("lint-fails");
    std::fs::write(w.t.join("fail-plutil"), "").unwrap();
    let (r, _) = w.run();
    let err = r.unwrap_err();
    assert!(
        err.contains("plutil") && err.contains("keeps running"),
        "{err}"
    );
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
    let p = Paths::for_home(&w.home);
    assert!(!p.plist.exists() && !p.bin.exists() && !p.bridge_json.exists());
    // Nothing staged is left.
    let left: Vec<_> = std::fs::read_dir(&p.share)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_failure_after_stopping_says_vrelay_is_stopped() {
    let w = ok_world("bootstrap-fails");
    std::fs::write(w.t.join("fail-bootstrap"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(err.contains("Input/output error"), "{err}");
    assert!(
        err.contains("vrelay is stopped") && err.contains("install again"),
        "{err}"
    );
}

#[test]
fn a_disabled_service_is_enabled_and_loads() {
    let w = ok_world("disabled");
    std::fs::write(w.t.join("disabled"), "").unwrap();
    w.run().0.unwrap();
    assert!(w.t.join("loaded").exists());
}

#[test]
fn a_stop_timeout_cleans_the_staged_copy() {
    let w = ok_world("stuck");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    let before = std::fs::read(&p.bin).unwrap();
    std::fs::write(w.t.join("stuck"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("did not stop") && err.contains("Nothing was replaced"),
        "{err}"
    );
    let mut names: Vec<_> = std::fs::read_dir(&p.share)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, NEW_LAYOUT);
    assert_eq!(std::fs::read(&p.bin).unwrap(), before);
}

#[test]
fn signing_retries_the_timestamp_server_three_times() {
    let w = ok_world("sign-retry");
    std::fs::write(w.t.join("sign-failures"), "2").unwrap();
    w.run().0.unwrap();
    assert_eq!(
        w.calls().matches("codesign --force").count(),
        3,
        "{}",
        w.calls()
    );
    let w = ok_world("sign-gives-up");
    std::fs::write(w.t.join("sign-failures"), "9").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("timestamp service unavailable") && err.contains("keeps running"),
        "{err}"
    );
    assert_eq!(
        w.calls().matches("codesign --force").count(),
        3,
        "{}",
        w.calls()
    );
}

#[test]
fn a_folder_with_execroot_and_external_but_no_marker_is_not_an_output_base() {
    let t = outside_dir("node-lookalike");
    let _rm = Rm(t.clone());
    // Someone's own folder that happens to hold both names.
    std::fs::create_dir_all(t.join("tools/execroot")).unwrap();
    std::fs::create_dir_all(t.join("tools/external")).unwrap();
    let node = fake_node(&t.join("tools/node/bin"), None);
    assert_eq!(unstable_node(&node, None), None);
    assert_eq!(resolve_node(Some(&node), None, None).unwrap(), node);
    // With Bazel's marker it is one, and --node is refused too.
    std::fs::write(t.join("tools/DO_NOT_BUILD_HERE"), "").unwrap();
    let why = unstable_node(&node, None).unwrap();
    assert!(why.contains("output base"), "{why}");
    let err = resolve_node(Some(&node), None, None).unwrap_err();
    assert!(
        err.contains("output base") && err.contains("--node"),
        "{err}"
    );
}

#[test]
fn search_lost_after_loading_says_vrelay_is_running_without_search() {
    let w = ok_world("rg-after-load");
    std::fs::write(w.t.join("break-rg"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(err.contains("installed and running"), "{err}");
    assert!(err.contains("search will not work"), "{err}");
    assert!(err.contains("run the install again"), "{err}");
    assert!(
        !err.contains("keeps running") && !err.contains("is stopped"),
        "{err}"
    );
    assert!(w.t.join("loaded").exists());
}

// ---- The update agent ------------------------------------------------------

#[test]
fn the_update_plist_runs_vrelay_update_at_load_and_every_six_hours() {
    let p = render_plist(
        UPDATE_TEMPLATE,
        Path::new("/Users/a&b/.local/share/vrelay/vrelay"),
        &["update"],
        Path::new("/Users/a&b/Library/Logs/vrelay/update-agent.log"),
        "/opt/homebrew/bin:/usr/bin:/bin",
    );
    assert!(!p.contains("__"), "{p}");
    assert!(
        p.contains("<string>com.vitruvian.vrelay.update</string>"),
        "{p}"
    );
    assert!(
        p.contains(
            "<string>/Users/a&amp;b/.local/share/vrelay/vrelay</string>\n\t\t<string>update</string>"
        ),
        "{p}"
    );
    assert!(p.contains("<key>RunAtLoad</key>\n\t<true/>"), "{p}");
    assert!(
        p.contains("<key>StartInterval</key>\n\t<integer>21600</integer>"),
        "{p}"
    );
    // It runs and finishes: launchd must not restart it.
    assert!(!p.contains("KeepAlive"), "{p}");
    assert!(
        p.contains("<string>/opt/homebrew/bin:/usr/bin:/bin</string>"),
        "{p}"
    );
    assert_eq!(
        p.matches("<string>/Users/a&amp;b/Library/Logs/vrelay/update-agent.log</string>")
            .count(),
        2,
        "{p}"
    );
    // The real thing accepts it, where there is one.
    if Path::new("/usr/bin/plutil").exists() {
        let t = outside_dir("update-plist-lint");
        let _rm = Rm(t.clone());
        std::fs::write(t.join("u.plist"), &p).unwrap();
        let lint = Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(t.join("u.plist"))
            .output()
            .unwrap();
        assert!(
            lint.status.success(),
            "{}",
            String::from_utf8_lossy(&lint.stdout)
        );
    }
    // The two agents are different services.
    assert_ne!(LABEL, UPDATE_LABEL);
}

#[test]
fn install_writes_and_loads_the_update_agent_after_the_main_one() {
    let w = ok_world("update-agent");
    let (r, out) = w.run();
    r.unwrap();
    let p = Paths::for_home(&w.home);
    let plist = std::fs::read_to_string(&p.update_plist).unwrap();
    assert!(plist.contains("<string>update</string>"), "{plist}");
    assert!(
        plist.contains(&format!("<string>{}</string>", p.update_log.display())),
        "{plist}"
    );
    assert!(
        plist.contains(&format!("<string>{}</string>", p.app_bin.display())),
        "{plist}"
    );
    assert_eq!(p.update_log, p.log_dir.join("update-agent.log"));
    assert!(w.t.join("loaded-update").exists());
    let calls = w.calls();
    let main = calls
        .find(&format!(
            "launchctl bootstrap gui/{UID} {}",
            p.plist.display()
        ))
        .unwrap();
    let update = calls
        .find(&format!(
            "launchctl bootstrap gui/{UID} {}",
            p.update_plist.display()
        ))
        .unwrap();
    assert!(main < update, "{calls}");
    // The plist was linted before anything was stopped.
    assert!(
        calls.contains(&format!(
            "plutil -lint {}",
            p.share
                .join("com.vitruvian.vrelay.update.plist.new")
                .display()
        )),
        "{calls}"
    );
    assert!(
        out.contains("every 6 hours") && out.contains("update --disable"),
        "{out}"
    );
    // Nothing staged is left.
    let mut names: Vec<_> = std::fs::read_dir(&p.share)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, NEW_LAYOUT);
}

#[test]
fn reinstalling_leaves_an_unchanged_update_agent_alone() {
    let w = ok_world("update-agent-same");
    w.run().0.unwrap();
    let update_plist = Paths::for_home(&w.home).update_plist;
    let loads = |calls: &str| {
        calls
            .matches(&format!(
                "launchctl bootstrap gui/{UID} {}",
                update_plist.display()
            ))
            .count()
    };
    assert_eq!(loads(&w.calls()), 1);
    w.run().0.unwrap();
    let calls = w.calls();
    // Loaded with this very plist: no stop, no second load.
    assert_eq!(loads(&calls), 1, "{calls}");
    assert!(
        !calls.contains("launchctl bootout gui/501/com.vitruvian.vrelay.update"),
        "{calls}"
    );
    assert!(w.t.join("loaded-update").exists());
}

#[test]
fn a_changed_update_plist_is_reloaded_except_by_the_update_itself() {
    let w = ok_world("update-agent-changed");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    // The installed plist is out of date (an older vrelay's).
    std::fs::write(&p.update_plist, "old").unwrap();
    let mut w2 = w;
    w2.install.updating = true;
    w2.run().0.unwrap();
    let calls = w2.calls();
    // Run by `vrelay update`: its own agent is its parent, and is not stopped.
    assert!(
        !calls.contains("launchctl bootout gui/501/com.vitruvian.vrelay.update"),
        "{calls}"
    );
    assert_ne!(std::fs::read_to_string(&p.update_plist).unwrap(), "old");
    // Run by a person: the agent is stopped and loaded again.
    std::fs::write(&p.update_plist, "old").unwrap();
    w2.install.updating = false;
    w2.run().0.unwrap();
    assert!(
        w2.calls()
            .contains("launchctl bootout gui/501/com.vitruvian.vrelay.update"),
        "{}",
        w2.calls()
    );
    assert!(w2.t.join("loaded-update").exists());
}

#[test]
fn a_failing_update_agent_is_a_warning_not_a_failed_install() {
    let w = ok_world("update-agent-fails");
    std::fs::write(w.t.join("fail-update-bootstrap"), "").unwrap();
    let (r, out) = w.run();
    r.unwrap();
    assert!(
        out.contains("warning:")
            && out.contains("update agent")
            && out.contains("update agent refused"),
        "{out}"
    );
    // The connector itself is installed and loaded.
    assert!(w.t.join("loaded").exists());
    assert!(Paths::for_home(&w.home).bin.is_file());
}

#[test]
fn uninstall_stops_and_removes_the_update_agent_first() {
    let w = ok_world("uninstall-update");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    assert!(p.update_plist.exists());
    let mut out = Vec::new();
    uninstall(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &mut out,
    )
    .unwrap();
    assert!(!p.update_plist.exists() && !p.plist.exists());
    assert!(!w.t.join("loaded-update").exists());
    let calls = w.calls();
    let update = calls
        .find(&format!(
            "launchctl bootout gui/{UID}/com.vitruvian.vrelay.update"
        ))
        .unwrap();
    let main = calls
        .rfind(&format!(
            "launchctl bootout gui/{UID}/com.vitruvian.vrelay\n"
        ))
        .unwrap();
    assert!(update < main, "the update agent goes first: {calls}");
    assert!(String::from_utf8(out).unwrap().contains(UPDATE_LABEL));
}

// ---- A failed install puts the old one back --------------------------------

fn installed_then(name: &str) -> (World, Vec<u8>, String) {
    let w = ok_world(name);
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    // What a person would have: the old binary says so.
    std::fs::write(&p.bin, "#!/bin/sh\necho OLD\n").unwrap();
    std::fs::set_permissions(&p.bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(p.node_modules.join("old-marker"), "old").unwrap();
    let old_bridge = std::fs::read(&p.bridge_json).unwrap();
    let old_plist = std::fs::read_to_string(&p.plist).unwrap();
    (w, old_bridge, old_plist)
}

fn assert_old_install_is_back(w: &World, old_bridge: &[u8], old_plist: &str) {
    let p = Paths::for_home(&w.home);
    assert_eq!(
        std::fs::read_to_string(&p.bin).unwrap(),
        "#!/bin/sh\necho OLD\n"
    );
    assert!(p.node_modules.join("old-marker").exists());
    assert_eq!(std::fs::read(&p.bridge_json).unwrap(), old_bridge);
    assert_eq!(std::fs::read_to_string(&p.plist).unwrap(), old_plist);
    let mut names: Vec<_> = std::fs::read_dir(&p.share)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, NEW_LAYOUT, "nothing staged is left");
}

#[test]
fn a_failed_load_puts_the_previous_vrelay_back_and_starts_it() {
    let (w, old_bridge, old_plist) = installed_then("rollback");
    std::fs::write(w.t.join("fail-bootstrap-once"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(err.contains("Input/output error"), "{err}");
    assert!(
        err.contains("previous vrelay is back and running again"),
        "{err}"
    );
    assert!(!err.contains("is stopped"), "{err}");
    assert_old_install_is_back(&w, &old_bridge, &old_plist);
    // And it is the old one that is loaded.
    assert!(w.t.join("loaded").exists());
}

#[test]
fn if_putting_the_old_one_back_fails_too_it_says_vrelay_is_stopped() {
    let (w, old_bridge, old_plist) = installed_then("rollback-fails");
    std::fs::write(w.t.join("fail-bootstrap"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("Putting the previous vrelay back also failed"),
        "{err}"
    );
    assert!(err.contains("vrelay is stopped"), "{err}");
    // The files are the old ones all the same, so one more install fixes it.
    assert_old_install_is_back(&w, &old_bridge, &old_plist);
}

#[test]
fn a_failed_first_install_leaves_nothing_to_put_back() {
    let w = ok_world("rollback-none");
    std::fs::write(w.t.join("fail-bootstrap"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(err.contains("vrelay is stopped"), "{err}");
    let p = Paths::for_home(&w.home);
    assert!(!p.bin.exists() && !p.node_modules.exists() && !p.bridge_json.exists());
    assert!(std::fs::symlink_metadata(&p.app).is_err());
    assert!(!p.plist.exists());
}

// ---- --from: installing a release ------------------------------------------

/// An unpacked release folder, the way `package` lays it out.
fn release_dir(w: &World) -> PathBuf {
    let dir = w.t.join("vrelay-9.9.9");
    std::fs::create_dir_all(&dir).unwrap();
    script(&dir.join("vrelay"), "echo RELEASE");
    script(&dir.join("install"), "echo install");
    std::fs::write(dir.join("com.vitruvian.vrelay.plist"), TEMPLATE).unwrap();
    std::fs::write(
        dir.join("com.vitruvian.vrelay.update.plist"),
        UPDATE_TEMPLATE,
    )
    .unwrap();
    fake_package(&dir.join("node_modules"), &rg_platform().unwrap());
    crate::bundle::assemble_app(&dir, &dir.join("vrelay"), "9.9.9").unwrap();
    dir
}

fn from_world(name: &str) -> World {
    let mut w = ok_world(name);
    let dir = release_dir(&w);
    w.install.inputs = Inputs::from_release_dir(&dir).unwrap();
    w.install.from_release = true;
    // What `package` would have sealed into the installer.
    w.install.payload = Some(crate::payload::compute(&dir).unwrap());
    w
}

#[test]
fn from_installs_a_release_without_signing_it_again() {
    let w = from_world("from-ok");
    let (r, out) = w.run();
    r.unwrap();
    let calls = w.calls();
    // Checked, never re-signed, and no keychain involved.
    assert!(!calls.contains("--force"), "{calls}");
    assert!(!calls.contains("security"), "{calls}");
    assert!(calls.contains("codesign --verify --strict"), "{calls}");
    assert!(calls.contains("codesign -dvv"), "{calls}");
    // The release's vrelay is checked where it is, before anything is
    // copied (the payload hash pins it to this installer). It is not what is
    // installed: the app is, and vrelay gives the team the app must match.
    let vrelay = release_of(&w).join("vrelay");
    assert!(
        calls.contains(&format!(
            "codesign --verify --strict {}\n",
            vrelay.display()
        )),
        "{calls}"
    );
    // Against the same requirement `vrelay update` uses: the signer's team.
    let requirement =
        vitruvian_relay_connector::update::developer_id_requirement("TEAM123456").unwrap();
    for checked in [vrelay, release_of(&w).join("Vitruvian Desktop Relay.app")] {
        assert!(
            calls.contains(&format!(
                "codesign --verify --strict -R={requirement} {}\n",
                checked.display()
            )),
            "{calls}"
        );
    }
    let p = Paths::for_home(&w.home);
    assert_eq!(
        std::fs::read_to_string(&p.bin).unwrap(),
        "#!/bin/sh\necho RELEASE\n"
    );
    assert!(
        out.contains("signed by Developer ID Application: Some One (TEAM123456) [TEAM123456]"),
        "{out}"
    );
    assert!(out.contains("install --uninstall"), "{out}");
    assert!(w.t.join("loaded").exists() && w.t.join("loaded-update").exists());
}

#[test]
fn from_refuses_an_unsigned_binary_and_changes_nothing() {
    let w = from_world("from-unsigned");
    std::fs::write(w.t.join("unsigned-bin"), "").unwrap();
    let (r, _) = w.run();
    let err = r.unwrap_err();
    assert!(
        err.contains("does not carry a valid code signature") && err.contains("not signed at all"),
        "{err}"
    );
    assert!(err.contains("keeps running"), "{err}");
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
    assert!(
        !w.calls().contains("--force"),
        "it must not sign it either: {}",
        w.calls()
    );
    let p = Paths::for_home(&w.home);
    assert!(!p.bin.exists() && !p.plist.exists() && !p.bridge_json.exists());
    // Refused before anything was staged.
    assert!(!p.share.exists(), "nothing was staged");
}

#[test]
fn from_refuses_a_signature_that_is_not_a_developer_id() {
    let w = from_world("from-adhoc");
    std::fs::write(w.t.join("adhoc"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("not with a Developer ID Application certificate"),
        "{err}"
    );
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
    assert!(!Paths::for_home(&w.home).bin.exists());
}

#[test]
fn from_refuses_a_valid_signature_from_a_development_certificate() {
    // Signed, with a Team ID, but not a Developer ID: not a release build.
    let w = from_world("from-dev-cert");
    std::fs::write(w.t.join("dev-cert"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("not with a Developer ID Application certificate")
            && err.contains("Apple Development"),
        "{err}"
    );
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
    assert!(!Paths::for_home(&w.home).bin.exists());
}

#[test]
fn from_holds_a_release_to_the_developer_id_requirement_not_a_name() {
    // Validly signed, and the certificate's name starts "Developer ID
    // Application:", but it does not satisfy the requirement (not issued
    // through Apple's chain, say): refused, and nothing changes.
    let w = from_world("from-requirement");
    std::fs::write(w.t.join("fails-requirement"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("not a Developer ID Application one of team TEAM123456 issued by Apple")
            && err.contains("failed to satisfy"),
        "{err}"
    );
    assert!(err.contains("keeps running"), "{err}");
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
    assert!(!Paths::for_home(&w.home).bin.exists());
}

#[test]
fn from_cannot_be_combined_with_unsigned() {
    let mut w = from_world("from-unsigned-flag");
    w.install.unsigned = true;
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("--from") && err.contains("--unsigned"),
        "{err}"
    );
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
}

#[test]
fn from_refuses_a_release_whose_node_modules_link_to_an_absolute_path() {
    let w = from_world("from-abs-link");
    let nm = w.t.join("vrelay-9.9.9/node_modules");
    std::fs::write(w.t.join("secret"), "s3cret").unwrap();
    std::os::unix::fs::symlink(w.t.join("secret"), nm.join("leak")).unwrap();
    let err = w.run().0.unwrap_err();
    // Caught by the payload check, before anything is copied.
    assert!(err.contains("outside the folder"), "{err}");
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
    // A Bazel install (not --from) still follows them: that is how it flattens
    // the runfiles.
    let mut w = ok_world("from-abs-link-bazel");
    let nm = &w.install.inputs.node_modules;
    std::fs::write(w.t.join("secret"), "s3cret").unwrap();
    std::os::unix::fs::symlink(w.t.join("secret"), nm.join("leak")).unwrap();
    w.install.from_release = false;
    w.run().0.unwrap();
}

#[test]
fn from_takes_only_a_release_folder() {
    let t = test_dir("from-dir");
    let err = Inputs::from_release_dir(&t.join("nowhere")).unwrap_err();
    assert!(err.contains("unpacked release folder"), "{err}");
    // Each part is needed.
    for missing in [
        "vrelay",
        "node_modules",
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
    ] {
        let dir = t.join(format!("without-{missing}"));
        std::fs::create_dir_all(&dir).unwrap();
        script(&dir.join("vrelay"), "echo");
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        std::fs::write(dir.join("com.vitruvian.vrelay.plist"), "").unwrap();
        std::fs::write(dir.join("com.vitruvian.vrelay.update.plist"), "").unwrap();
        let gone = dir.join(missing);
        if gone.is_dir() {
            std::fs::remove_dir_all(gone).unwrap();
        } else {
            std::fs::remove_file(gone).unwrap();
        }
        let err = Inputs::from_release_dir(&dir).unwrap_err();
        assert!(err.contains(missing), "{missing}: {err}");
    }
    // A binary that is a link is not taken: it could point anywhere.
    let dir = t.join("linked");
    std::fs::create_dir_all(dir.join("node_modules")).unwrap();
    std::fs::write(dir.join("com.vitruvian.vrelay.plist"), "").unwrap();
    std::fs::write(dir.join("com.vitruvian.vrelay.update.plist"), "").unwrap();
    std::os::unix::fs::symlink("/bin/sh", dir.join("vrelay")).unwrap();
    assert!(Inputs::from_release_dir(&dir).is_err());
}

#[test]
fn a_release_install_keeps_the_sign_in_the_key_and_the_rules() {
    let w = from_world("from-keeps");
    let state = w.home.join("Library/Application Support/vrelay");
    std::fs::create_dir_all(&state).unwrap();
    for (f, body) in [
        ("device.json", "{}"),
        ("rules.toml", "paused = false\n"),
        ("token.json", "t"),
    ] {
        std::fs::write(state.join(f), body).unwrap();
    }
    w.run().0.unwrap();
    for (f, body) in [
        ("device.json", "{}"),
        ("rules.toml", "paused = false\n"),
        ("token.json", "t"),
    ] {
        assert_eq!(std::fs::read_to_string(state.join(f)).unwrap(), body, "{f}");
    }
}

// ---- --from: the unsigned payload is pinned by the signed installer --------

fn release_of(w: &World) -> PathBuf {
    w.t.join("vrelay-9.9.9")
}

/// Nothing was done: no signature check even, no launchctl, no staging.
fn assert_untouched(w: &World) {
    let calls = w.calls();
    assert!(
        !calls.contains("launchctl") && !calls.contains("codesign"),
        "{calls}"
    );
    let p = Paths::for_home(&w.home);
    assert!(!p.share.exists(), "nothing was staged");
    assert!(!p.bin.exists() && !p.plist.exists() && !p.bridge_json.exists());
}

#[test]
fn from_refuses_one_changed_byte_of_node_modules_before_copying_anything() {
    let w = from_world("from-byte");
    let entry = std::fs::canonicalize(
        release_of(&w).join("node_modules/@wonderwhy-er/desktop-commander/dist/index.js"),
    )
    .unwrap();
    let mut bytes = std::fs::read(&entry).unwrap();
    bytes[0] ^= 1;
    std::fs::write(&entry, bytes).unwrap();
    let (r, out) = w.run();
    let err = r.unwrap_err();
    assert!(
        err.contains("does not match what this installer was built with")
            && err.contains("node_modules"),
        "{err}"
    );
    assert!(err.contains("keeps running"), "{err}");
    assert!(!out.contains("Installed"), "{out}");
    assert_untouched(&w);
}

#[test]
fn from_refuses_every_kind_of_change_to_the_release_folder() {
    type Change = fn(&Path);
    let changes: [(&str, Change); 5] = [
        ("a file added", |nm| {
            std::fs::write(nm.join("evil.js"), "x").unwrap()
        }),
        ("rg removed", |nm| {
            let rg = crate::layout::find_rg(nm, &rg_platform().unwrap()).unwrap();
            std::fs::remove_file(rg).unwrap();
        }),
        ("rg made not executable", |nm| {
            let rg = crate::layout::find_rg(nm, &rg_platform().unwrap()).unwrap();
            std::fs::set_permissions(rg, std::fs::Permissions::from_mode(0o644)).unwrap();
        }),
        ("an empty folder added", |nm| {
            std::fs::create_dir_all(nm.join("empty")).unwrap()
        }),
        ("a link retargeted", |nm| {
            let l = nm.join("@wonderwhy-er/desktop-commander");
            std::fs::remove_file(&l).unwrap();
            std::os::unix::fs::symlink("../.aspect_rules_js", l).unwrap();
        }),
    ];
    for (what, change) in changes {
        let w = from_world("from-change");
        change(&release_of(&w).join("node_modules"));
        let err = w.run().0.unwrap_err();
        assert!(err.contains("does not match"), "{what}: {err}");
        assert_untouched(&w);
    }
}

#[test]
fn from_refuses_a_different_vrelay_paired_with_this_installer() {
    // A genuine, signed, older vrelay (with its own node_modules, which would
    // pass the node_modules check if it were the only one) next to this
    // installer: refused, because the installer was sealed with one vrelay.
    let w = from_world("from-other-vrelay");
    script(&release_of(&w).join("vrelay"), "echo an older vrelay");
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("does not match what this installer was built with") && err.contains("vrelay"),
        "{err}"
    );
    assert_untouched(&w);
    // The same vrelay put back: installed.
    let w = from_world("from-same-vrelay");
    w.run().0.unwrap();
}

#[test]
fn from_refuses_an_installer_that_was_never_sealed() {
    let mut w = from_world("from-unsealed");
    w.install.payload = None;
    let err = w.run().0.unwrap_err();
    assert!(err.contains("not sealed"), "{err}");
    assert_untouched(&w);
}

#[test]
fn from_checks_a_plugin_folder_like_node_modules() {
    // No plugin sealed, one appears.
    let w = from_world("from-plugin-appears");
    let plugin = release_of(&w).join("plugin");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(plugin.join("x.md"), "x").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("plugin") && err.contains("does not match"),
        "{err}"
    );
    assert_untouched(&w);
    // Sealed with one: intact installs, a changed byte does not.
    let mut w = from_world("from-plugin-sealed");
    let plugin = release_of(&w).join("plugin");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(plugin.join("x.md"), "x").unwrap();
    w.install.payload = Some(crate::payload::compute(&release_of(&w)).unwrap());
    w.run().0.unwrap();
    let w2 = {
        let mut w2 = from_world("from-plugin-changed");
        let plugin = release_of(&w2).join("plugin");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("x.md"), "x").unwrap();
        w2.install.payload = Some(crate::payload::compute(&release_of(&w2)).unwrap());
        std::fs::write(plugin.join("x.md"), "y").unwrap();
        w2
    };
    assert!(w2.run().0.unwrap_err().contains("plugin"));
    assert_untouched(&w2);
}

#[test]
fn from_uses_the_plists_compiled_into_the_installer_and_refuses_other_ones() {
    for name in [
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
    ] {
        let w = from_world("from-plist");
        // A plist that would run something else at login.
        let evil = TEMPLATE.replace("__BIN__", "/tmp/evil");
        std::fs::write(release_of(&w).join(name), evil).unwrap();
        let err = w.run().0.unwrap_err();
        assert!(
            err.contains(name) && err.contains("compiled into this installer"),
            "{err}"
        );
        assert_untouched(&w);
    }
    // Intact, what is installed is the embedded text, rendered.
    let w = from_world("from-plist-ok");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    let main = std::fs::read_to_string(&p.plist).unwrap();
    assert_eq!(
        main,
        render_plist(
            crate::payload::EMBEDDED_PLIST,
            &p.app_bin,
            &["run"],
            &p.log,
            &plist_path_env(&w.install.node).unwrap()
        )
    );
}

#[test]
fn the_bazel_install_needs_no_payload_hash() {
    // Not --from: a tree just built from the checkout, no seal, and it works.
    let w = ok_world("bazel-no-payload");
    assert!(w.install.payload.is_none() && !w.install.from_release);
    w.run().0.unwrap();
    assert!(Paths::for_home(&w.home).bin.is_file());
}

// ------------------------------------------------------------ the plugins

/// What `vrelay agents ...` was run as, from the fake vrelay's log.
fn agent_runs(w: &World) -> Vec<String> {
    w.calls()
        .lines()
        .filter(|l| l.starts_with("vrelay agents "))
        .map(str::to_string)
        .collect()
}

#[test]
fn install_sets_up_the_agent_plugins_with_the_binary_it_just_installed() {
    let w = ok_world("agents-install");
    let (r, out) = w.run();
    r.unwrap();
    let bin = Paths::for_home(&w.home).bin;
    // Once, with that binary named by its full path, as the person whose
    // home this is (the fake launchctl is the real one's stand-in; this Mac's
    // own agents are never reached).
    assert_eq!(
        agent_runs(&w),
        [format!(
            "vrelay agents install --command {} HOME={}",
            bin.display(),
            w.home.display()
        )]
    );
    assert!(
        out.contains("Agents:\n  Claude Code  installed  stub line"),
        "{out}"
    );
    // After the connector is loaded, not before.
    let calls = w.calls();
    assert!(
        calls.find("launchctl bootstrap").unwrap() < calls.find("vrelay agents").unwrap(),
        "{calls}"
    );
}

#[test]
fn a_failing_agents_install_never_fails_the_install() {
    let w = ok_world("agents-fail");
    std::fs::write(w.t.join("agents-fail"), "").unwrap();
    let (r, out) = w.run();
    r.unwrap();
    assert!(out.contains("Installed vrelay as the LaunchAgent"), "{out}");
    assert!(
        out.contains("warning: vrelay is installed, but its plugin could not be set up"),
        "{out}"
    );
    assert!(out.contains("claude exploded"), "{out}");
    assert!(out.contains("agents install` to try again"), "{out}");
    // The connector is loaded and the rest of the install ran.
    assert!(w.t.join("loaded").exists());
    assert!(out.contains("It waits for a sign-in"), "{out}");
}

#[test]
fn a_hanging_agents_install_is_cut_off_and_the_install_still_succeeds() {
    let mut w = ok_world("agents-hang");
    w.install.timing.agents_wait = Duration::from_millis(500);
    std::fs::write(w.t.join("agents-hang"), "").unwrap();
    let start = std::time::Instant::now();
    let (r, out) = w.run();
    r.unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
    assert!(out.contains("did not finish within"), "{out}");
    assert!(w.t.join("loaded").exists());
}

#[test]
fn an_install_that_fails_sets_up_no_plugins() {
    // Stopped before anything was touched.
    let w = world("agents-no-identity", NO_IDENTITY, "v22.12.0", 0);
    assert!(w.run().0.is_err());
    assert!(agent_runs(&w).is_empty(), "{}", w.calls());
    // Rolled back after the new agent would not load.
    let w = ok_world("agents-rolled-back");
    w.run().0.unwrap();
    let before = agent_runs(&w).len();
    std::fs::write(w.t.join("fail-bootstrap"), "").unwrap();
    assert!(w.run().0.is_err());
    assert_eq!(agent_runs(&w).len(), before, "{}", w.calls());
}

#[test]
fn uninstall_takes_the_plugins_out_before_it_removes_the_binary() {
    let w = ok_world("agents-uninstall");
    w.run().0.unwrap();
    let bin = Paths::for_home(&w.home).bin;
    let mut out = Vec::new();
    uninstall(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &mut out,
    )
    .unwrap();
    let runs = agent_runs(&w);
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert_eq!(
        runs[1],
        format!("vrelay agents uninstall HOME={}", w.home.display())
    );
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("Agents:\n  Claude Code  installed  stub line"),
        "{out}"
    );
    // It ran while the binary was still there, and before the agent was stopped.
    let calls = w.calls();
    let at = calls.rfind("vrelay agents uninstall").unwrap();
    assert!(at < calls.rfind("launchctl bootout").unwrap(), "{calls}");
    assert!(!bin.exists());
}

#[test]
fn a_failing_agents_uninstall_never_fails_the_uninstall() {
    let w = ok_world("agents-uninstall-fail");
    w.run().0.unwrap();
    std::fs::write(w.t.join("agents-fail"), "").unwrap();
    let mut out = Vec::new();
    uninstall(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &mut out,
    )
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("warning: the vrelay plugin could not be removed from your agents"),
        "{out}"
    );
    assert!(out.contains("Removed the LaunchAgents"), "{out}");
    assert!(!Paths::for_home(&w.home).share.exists());
}

#[test]
fn an_agents_uninstall_that_fails_names_what_failed_and_says_so_again_last() {
    // `vrelay agents uninstall` prints its per-agent lines on stdout and only
    // "N of M failed" on stderr: the warning has both, and is the last thing
    // the uninstall prints, after everything else was removed.
    let w = ok_world("agents-uninstall-table");
    w.run().0.unwrap();
    std::fs::write(w.t.join("agents-fail-table"), "").unwrap();
    let mut out = Vec::new();
    uninstall(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &mut out,
    )
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(!Paths::for_home(&w.home).share.exists());
    let last = out.lines().rfind(|l| !l.trim().is_empty()).unwrap();
    assert!(
        last.starts_with("warning: the vrelay plugin could not be removed from your agents")
            && last.contains("/home/x/opencode.jsonc")
            && last.contains("1 of 5 agents failed"),
        "{out}"
    );
    assert!(
        out.find("Removed the LaunchAgents").unwrap() < out.rfind(last).unwrap(),
        "{out}"
    );
    // A uninstall that went well has no such line.
    let w = ok_world("agents-uninstall-well");
    w.run().0.unwrap();
    let mut out = Vec::new();
    uninstall(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &mut out,
    )
    .unwrap();
    assert!(!String::from_utf8(out).unwrap().contains("warning:"));
}

#[test]
fn uninstall_with_no_binary_runs_nothing_and_still_finishes() {
    let w = ok_world("agents-uninstall-nothing");
    let mut out = Vec::new();
    uninstall(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &mut out,
    )
    .unwrap();
    assert!(agent_runs(&w).is_empty());
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("so its plugin was not removed from your agents"),
        "{out}"
    );
    assert!(out.contains("Removed the LaunchAgents"), "{out}");
}

// ---- Install, uninstall and update do not run at once ------------------------

fn hold_lock(w: &World) -> vitruvian_relay_connector::update::UpdateLock {
    // A process forked by another test thread can hold a copy of a just-released
    // lock for a moment, until it execs: wait that out.
    vitruvian_relay_connector::update::lock_waiting(&w.install.state_dir, Duration::from_secs(5))
        .expect("the lock was free")
}

#[test]
fn an_install_while_an_update_runs_waits_and_then_refuses_changing_nothing() {
    let w = ok_world("lock-held");
    let held = hold_lock(&w);
    let started = std::time::Instant::now();
    let (r, out) = w.run();
    let err = r.unwrap_err();
    assert!(
        err.contains("another vrelay update, install or uninstall is running")
            && err.contains("Nothing was changed"),
        "{err}"
    );
    assert!(
        started.elapsed() >= Duration::from_millis(250),
        "it did not wait"
    );
    assert!(out.is_empty(), "{out}");
    assert_untouched(&w);
    assert!(!w.calls().contains("vrelay agents"), "{}", w.calls());
    drop(held);
    // Free now: the same install goes through.
    w.run().0.unwrap();
}

#[test]
fn the_lock_is_held_for_the_whole_install_and_let_go_after() {
    // The install takes 0.7 s to stop the old agent, inside its lock: an
    // update that tries for the lock meanwhile does not get it.
    let mut w = ok_world("lock-whole-install");
    w.run().0.unwrap();
    std::fs::write(w.t.join("slow-bootout"), "").unwrap();
    w.install.timing.bootout_wait = Some(Duration::from_secs(5));
    let state_dir = w.install.state_dir.clone();
    let prober = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        vitruvian_relay_connector::update::update_lock(&state_dir)
            .unwrap()
            .is_some()
    });
    w.run().0.unwrap();
    assert!(
        !prober.join().unwrap(),
        "the lock was free during the install"
    );
    // Done: it is free again.
    drop(hold_lock(&w));
}

#[test]
fn an_install_waits_for_a_short_update_and_goes_ahead() {
    let mut w = ok_world("lock-short");
    w.install.timing.lock_wait = Duration::from_secs(5);
    let held = hold_lock(&w);
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(held);
    });
    let started = std::time::Instant::now();
    w.run().0.unwrap();
    release.join().unwrap();
    assert!(started.elapsed() >= Duration::from_millis(250));
    assert!(Paths::for_home(&w.home).bin.is_file());
}

#[test]
fn a_new_install_says_to_set_up_permissions_next_and_an_update_does_not() {
    const NEXT: &str =
        "Next: run ~/.local/share/vrelay/vrelay permissions to set up macOS permissions.\n";
    let w = ok_world("next-permissions");
    let (r, out) = w.run();
    r.unwrap();
    assert!(out.ends_with(NEXT), "{out}");
    assert_eq!(out.matches("Next: ").count(), 1, "{out}");
    let mut w = ok_world("next-permissions-update");
    w.install.updating = true;
    let (r, out) = w.run();
    r.unwrap();
    assert!(!out.contains("Next: "), "{out}");
}

#[test]
fn the_install_an_update_runs_does_not_wait_for_the_lock_its_parent_holds() {
    let mut w = ok_world("lock-parent");
    let _held = hold_lock(&w);
    w.install.updating = true;
    w.run().0.unwrap();
    assert!(Paths::for_home(&w.home).bin.is_file());
}

#[test]
fn an_uninstall_takes_the_lock_too() {
    let w = ok_world("lock-uninstall");
    w.run().0.unwrap();
    let held = hold_lock(&w);
    let timing = Timing {
        lock_wait: Duration::from_millis(200),
        ..w.install.timing
    };
    let err = uninstall_with(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &timing,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(
        err.contains("is running") && err.contains("Nothing was changed"),
        "{err}"
    );
    let p = Paths::for_home(&w.home);
    assert!(p.bin.is_file() && p.plist.is_file() && p.update_plist.is_file());
    drop(held);
    uninstall_with(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &timing,
        &mut Vec::new(),
    )
    .unwrap();
    assert!(!p.bin.exists());
}

#[test]
fn the_update_agent_is_loaded_last_after_the_plugins() {
    let w = ok_world("update-agent-last");
    w.run().0.unwrap();
    let calls = w.calls();
    let p = Paths::for_home(&w.home);
    let at = |needle: &str| {
        calls
            .find(needle)
            .unwrap_or_else(|| panic!("no {needle:?} in {calls}"))
    };
    let main = at(&format!(
        "launchctl bootstrap gui/{UID} {}",
        p.plist.display()
    ));
    let agents = at("vrelay agents install");
    let update = at(&format!(
        "launchctl bootstrap gui/{UID} {}",
        p.update_plist.display()
    ));
    assert!(main < agents && agents < update, "{calls}");
}

// ---- How long to wait for the agent to stop ----------------------------------

#[test]
fn the_shipped_plist_sets_the_exit_timeout_the_installer_reads() {
    assert_eq!(
        exit_timeout_secs(TEMPLATE),
        Some(vitruvian_relay_connector::stopping::EXIT_TIMEOUT_SECS)
    );
    let rendered = render_plist(
        TEMPLATE,
        Path::new("/b"),
        &["run"],
        Path::new("/l"),
        "/usr/bin",
    );
    assert_eq!(
        exit_timeout_secs(&rendered),
        Some(vitruvian_relay_connector::stopping::EXIT_TIMEOUT_SECS)
    );
    // The update agent runs and finishes: it has none.
    assert_eq!(exit_timeout_secs(UPDATE_TEMPLATE), None);
}

#[test]
fn the_exit_timeout_is_read_from_the_plist() {
    let with = |n: &str| format!("<dict><key>ExitTimeOut</key>\n\t<integer>{n}</integer></dict>");
    assert_eq!(exit_timeout_secs(&with("60")), Some(60));
    assert_eq!(exit_timeout_secs(&with(" 7 ")), Some(7));
    assert_eq!(exit_timeout_secs(&with("soon")), None);
    assert_eq!(exit_timeout_secs("<dict></dict>"), None);
    // Another key's integer is not it.
    assert_eq!(
        exit_timeout_secs(
            "<key>ExitTimeOut</key><string>x</string><key>Y</key><integer>5</integer>"
        ),
        None
    );
}

#[test]
fn the_wait_is_launchds_exit_timeout_plus_a_margin_and_never_less_than_its_default() {
    let t = Timing::default();
    assert_eq!(
        t.bootout(Some("<key>ExitTimeOut</key><integer>60</integer>")),
        Duration::from_secs(65)
    );
    assert_eq!(t.bootout(Some(TEMPLATE)), Duration::from_secs(35));
    // An older plist with no ExitTimeOut is stopped by launchd after 20 s.
    assert_eq!(t.bootout(Some("<dict/>")), Duration::from_secs(25));
    assert_eq!(t.bootout(None), Duration::from_secs(25));
    // The old 10 seconds was shorter than launchd's own limit.
    assert!(t.bootout(None) > Duration::from_secs(20));
    // A fixed wait (tests) wins.
    let fixed = Timing {
        bootout_wait: Some(Duration::from_millis(5)),
        ..t
    };
    assert_eq!(fixed.bootout(Some(TEMPLATE)), Duration::from_millis(5));
}

#[test]
fn the_install_waits_as_long_as_launchd_gives_the_agent_to_exit() {
    // The agent takes 0.7 s to stop. Its installed plist says launchd allows 1 s.
    let mut w = ok_world("exit-timeout");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    let installed = std::fs::read_to_string(&p.plist)
        .unwrap()
        .replace("<integer>20</integer>", "<integer>1</integer>");
    std::fs::write(&p.plist, installed).unwrap();
    std::fs::write(w.t.join("slow-bootout"), "").unwrap();
    // A fixed 400 ms would give up on it.
    let err = w.run().0.unwrap_err();
    assert!(err.contains("did not stop within 0.4"), "{err}");
    // Let that attempt's slow stop finish before the next one starts.
    std::thread::sleep(Duration::from_millis(900));
    std::fs::write(w.t.join("loaded"), "").unwrap();
    // Read from the plist (1 s), it waits long enough.
    w.install.timing.bootout_wait = None;
    w.run().0.unwrap();
    assert!(w.t.join("loaded").exists());
}

#[test]
fn a_stopping_vrelay_finishes_its_calls_before_launchd_would_kill_it() {
    use vitruvian_relay_connector::stopping;
    // launchd kills the agent ExitTimeOut seconds after SIGTERM. Every step of a
    // stop (waiting for calls, sending results, closing dialogs, stopping
    // desktop-commander) adds up inside the budget, and the budget inside that.
    let exit = exit_timeout_secs(TEMPLATE).expect("the plist sets ExitTimeOut");
    let timing = vitruvian_relay_connector::link::Timing::default();
    assert_eq!(timing.drain_wait, Duration::from_secs(stopping::DRAIN_SECS));
    assert_eq!(timing.flush_wait, Duration::from_secs(stopping::FLUSH_SECS));
    assert_eq!(exit, stopping::EXIT_TIMEOUT_SECS);
    assert!(
        stopping::steps_total() <= Duration::from_secs(stopping::STOP_SECS),
        "{:?} of steps against a budget of {} s",
        stopping::steps_total(),
        stopping::STOP_SECS
    );
    assert!(
        stopping::STOP_SECS + 5 <= exit,
        "a stop budget of {} s against launchd's {exit} s",
        stopping::STOP_SECS
    );
    // And the installer waits for the agent to be gone longer than that.
    assert!(Timing::default().bootout(Some(TEMPLATE)) > Duration::from_secs(exit));
}

// ---- Vitruvian Desktop Relay.app: the bundle, the link, upgrade and roll back --------

/// What is in `~/.local/share/vrelay`, sorted.
fn share_names(p: &Paths) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(&p.share)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

const NEW_LAYOUT: [&str; 4] = [
    "Vitruvian Desktop Relay.app",
    "bridge.json",
    "node_modules",
    "vrelay",
];
const OLD_LAYOUT: [&str; 3] = ["bridge.json", "node_modules", "vrelay"];

/// The layout this install makes: the app, and `vrelay` a relative link to
/// the executable inside it.
fn assert_new_layout(p: &Paths) {
    assert!(
        std::fs::symlink_metadata(&p.app).unwrap().is_dir(),
        "{} is not a folder",
        p.app.display()
    );
    assert!(std::fs::symlink_metadata(&p.bin)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        std::fs::read_link(&p.bin).unwrap(),
        Path::new("Vitruvian Desktop Relay.app/Contents/MacOS/vrelay")
    );
    assert_eq!(
        std::fs::canonicalize(&p.bin).unwrap(),
        std::fs::canonicalize(&p.app_bin).unwrap()
    );
    assert_eq!(share_names(p), NEW_LAYOUT, "nothing staged or old is left");
}

/// Turns an install into what vrelay 0.1.5 left: `vrelay` a plain file (that
/// says OLD), no app.
fn make_0_1_5_layout(p: &Paths) {
    std::fs::remove_dir_all(&p.app).unwrap();
    std::fs::remove_file(&p.bin).unwrap();
    std::fs::write(&p.bin, "#!/bin/sh\necho OLD\n").unwrap();
    std::fs::set_permissions(&p.bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(share_names(p), OLD_LAYOUT);
}

#[test]
fn app_paths_are_inside_share() {
    let p = Paths::for_home(Path::new("/Users/a"));
    assert_eq!(
        p.app,
        Path::new("/Users/a/.local/share/vrelay/Vitruvian Desktop Relay.app")
    );
    assert_eq!(
        p.app_bin,
        Path::new("/Users/a/.local/share/vrelay/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay")
    );
    // The stable path agents are given does not move.
    assert_eq!(p.bin, Path::new("/Users/a/.local/share/vrelay/vrelay"));
}

#[test]
fn install_lays_out_app_and_link() {
    let w = ok_world("app-layout");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    assert_new_layout(&p);
    // The app is the one assembled around the runfiles vrelay.
    assert_eq!(
        std::fs::read(&p.app_bin).unwrap(),
        std::fs::read(&w.install.inputs.vrelay).unwrap()
    );
    let info = std::fs::read_to_string(p.app.join("Contents/Info.plist")).unwrap();
    assert!(
        info.contains(&format!(
            "<string>{}</string>",
            vitruvian_relay_connector::version::VERSION
        )),
        "{info}"
    );
    // Signed as a bundle, with the Developer ID, before anything was stopped.
    let calls = w.calls();
    let built = p
        .share
        .join("Vitruvian Desktop Relay.app.build")
        .join("Vitruvian Desktop Relay.app");
    // (With the entitlements, from a temporary file whose path is cut out.)
    let sign = calls
        .find("codesign --force --strip-disallowed-xattrs --options runtime --timestamp --entitlements ")
        .unwrap_or_else(|| panic!("{calls}"));
    let line = calls[sign..].lines().next().unwrap();
    assert!(
        line.ends_with(&format!(
            "/vrelay.entitlements --sign FEDCBA9876543210FEDCBA9876543210FEDCBA98 {}",
            built.display()
        )),
        "{line}"
    );
    assert!(sign < calls.find("launchctl bootout").unwrap(), "{calls}");
    // A second install replaces it the same way.
    w.run().0.unwrap();
    assert_new_layout(&p);
}

#[test]
fn unsigned_install_signs_the_app_ad_hoc() {
    let mut w = world("app-unsigned", NO_IDENTITY, "v22.12.0", 0);
    w.install.unsigned = true;
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    assert_new_layout(&p);
    let calls = w.calls();
    let built = p
        .share
        .join("Vitruvian Desktop Relay.app.build")
        .join("Vitruvian Desktop Relay.app");
    assert!(
        calls.contains(&format!("codesign --force --sign - {}\n", built.display())),
        "{calls}"
    );
    assert!(!calls.contains("--timestamp"), "{calls}");
    // Ad hoc signing carries no entitlements.
    assert!(!calls.contains("--entitlements"), "{calls}");
    assert!(!calls.contains("security"), "{calls}");
}

/// The first `<string>` in a plist's `ProgramArguments`.
fn program(plist: &str) -> String {
    let after = plist.split("<key>ProgramArguments</key>").nth(1).unwrap();
    let start = after.find("<string>").unwrap() + "<string>".len();
    let end = after[start..].find("</string>").unwrap() + start;
    after[start..end].to_string()
}

#[test]
fn plists_run_the_bundle() {
    let w = ok_world("app-plists");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    let want = xml_escape(p.app_bin.to_str().unwrap());
    assert!(want.contains("Vitruvian Desktop Relay.app/"), "{want}");
    for path in [&p.plist, &p.update_plist] {
        let plist = std::fs::read_to_string(path).unwrap();
        assert_eq!(program(&plist), want, "{plist}");
        // Whitespace between tags means nothing to a plist reader.
        let tight: String = plist
            .split('\n')
            .map(str::trim)
            .collect::<Vec<_>>()
            .concat();
        assert!(
            tight.contains(
                "<key>AssociatedBundleIdentifiers</key><array><string>dev.vitruvian.vrelay\
                 </string></array>"
            ),
            "{plist}"
        );
    }
    // And the templates themselves say so, for every installer that renders them.
    for t in [TEMPLATE, UPDATE_TEMPLATE] {
        assert!(t.contains("<key>AssociatedBundleIdentifiers</key>"), "{t}");
    }
}

#[test]
fn upgrade_from_regular_file_layout() {
    let w = ok_world("app-upgrade");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    make_0_1_5_layout(&p);
    w.run().0.unwrap();
    assert_new_layout(&p);
    assert!(!p.share.join("vrelay.old").exists());
    assert!(!p.share.join("Vitruvian Desktop Relay.app.old").exists());
}

/// The new version is in and running when the previous one's `.old` copies
/// are removed: if that fails, the install says so and still succeeds (a
/// roll back now would stop a working agent over a leftover folder).
#[test]
fn a_leftover_old_copy_is_reported_not_an_install_failure() {
    let w = ok_world("app-old-left");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    std::fs::write(w.t.join("calls.log"), "").unwrap();
    let (r, out) = {
        let _fail = FailAt::set("clean");
        w.run()
    };
    r.unwrap_or_else(|e| panic!("the install failed over the .old copy: {e}\n{out}"));
    assert!(
        out.contains("warning: could not remove the previous version's copy")
            && out.contains("injected failure at clean"),
        "{out}"
    );
    assert!(out.contains("Installed vrelay as the LaunchAgent"), "{out}");
    // The new version is in place; the old copies are what was left.
    assert_eq!(
        std::fs::read_link(&p.bin).unwrap(),
        Path::new("Vitruvian Desktop Relay.app/Contents/MacOS/vrelay")
    );
    assert!(p.app_bin.exists());
    assert!(p.share.join("Vitruvian Desktop Relay.app.old").exists());
    // Loaded once, by the install; no roll back.
    let calls = w.calls();
    let load = format!("launchctl bootstrap gui/{UID} {}\n", p.plist.display());
    assert_eq!(calls.matches(&load).count(), 1, "{calls}");
    assert!(w.t.join("loaded").exists());
    // The next install removes what was left.
    w.run().0.unwrap();
    assert_new_layout(&p);
}

/// Puts a folder's mode back when dropped, so a failed test leaves no
/// read-only folder for the next run's clean-up to trip on.
struct ModeBack(PathBuf, u32);

impl Drop for ModeBack {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(self.1));
    }
}

/// A leftover `.old` from an earlier install that cannot be removed is found
/// before the running agent is stopped: the install fails with nothing
/// stopped, moved or replaced, and names the path.
#[test]
fn an_unremovable_old_copy_fails_before_the_agent_is_stopped() {
    let w = ok_world("app-old-stuck");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    // `Vitruvian Desktop Relay.app.old/locked/file`, with `locked` read-only: the
    // file in it cannot be deleted, so neither can the folder.
    let old_app = p.share.join("Vitruvian Desktop Relay.app.old");
    let locked = old_app.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("file"), "x").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let _back = ModeBack(locked.clone(), 0o755);
    // Root deletes it anyway (the Linux CI runner is root): there the same
    // refusal is injected at the same step.
    let _root = (unsafe { libc::geteuid() } == 0).then(|| FailAt::set("clear-old"));
    let names = share_names(&p);
    let app_bin = std::fs::read(&p.app_bin).unwrap();
    let link = std::fs::read_link(&p.bin).unwrap();
    let plist = std::fs::read(&p.plist).unwrap();
    let bridge = std::fs::read(&p.bridge_json).unwrap();
    std::fs::write(p.node_modules.join("live-marker"), "live").unwrap();
    std::fs::write(w.t.join("calls.log"), "").unwrap();
    let (r, out) = w.run();
    let err = r.unwrap_err();
    assert!(err.contains(old_app.to_str().unwrap()), "{err}");
    assert!(err.contains(UNTOUCHED), "{err}");
    // Never stopped, so still loaded; and nothing loaded again.
    let calls = w.calls();
    assert!(!calls.contains("launchctl bootout"), "{calls}");
    assert!(!calls.contains("launchctl bootstrap"), "{calls}");
    assert!(w.t.join("loaded").exists(), "the old agent is not loaded");
    // The live install is as it was, and nothing staged is left.
    assert_eq!(share_names(&p), names, "{out}");
    assert_eq!(std::fs::read(&p.app_bin).unwrap(), app_bin);
    assert_eq!(std::fs::read_link(&p.bin).unwrap(), link);
    assert_eq!(std::fs::read(&p.plist).unwrap(), plist);
    assert_eq!(std::fs::read(&p.bridge_json).unwrap(), bridge);
    assert!(p.node_modules.join("live-marker").exists());
}

#[test]
fn rollback_restores_regular_file_layout() {
    let w = ok_world("app-rollback-file");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    make_0_1_5_layout(&p);
    let old_plist = std::fs::read_to_string(&p.plist).unwrap();
    let old_bridge = std::fs::read(&p.bridge_json).unwrap();
    std::fs::write(w.t.join("fail-bootstrap-once"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("previous vrelay is back and running again"),
        "{err}"
    );
    let meta = std::fs::symlink_metadata(&p.bin).unwrap();
    assert!(meta.file_type().is_file(), "vrelay is a plain file again");
    assert_eq!(
        std::fs::read_to_string(&p.bin).unwrap(),
        "#!/bin/sh\necho OLD\n"
    );
    assert!(
        std::fs::symlink_metadata(&p.app).is_err(),
        "the app is gone"
    );
    assert_eq!(std::fs::read_to_string(&p.plist).unwrap(), old_plist);
    assert_eq!(std::fs::read(&p.bridge_json).unwrap(), old_bridge);
    assert_eq!(share_names(&p), OLD_LAYOUT);
    assert!(w.t.join("loaded").exists());
}

#[test]
fn rollback_restores_previous_app() {
    let w = ok_world("app-rollback-app");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    // An older app: its executable says OLD, and it has a file of its own.
    std::fs::write(&p.app_bin, "#!/bin/sh\necho OLD APP\n").unwrap();
    std::fs::write(p.app.join("Contents/Resources/old-marker"), "old").unwrap();
    let old_plist = std::fs::read_to_string(&p.plist).unwrap();
    std::fs::write(w.t.join("fail-bootstrap-once"), "").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(
        err.contains("previous vrelay is back and running again"),
        "{err}"
    );
    assert_new_layout(&p);
    assert!(p.app.join("Contents/Resources/old-marker").exists());
    assert_eq!(
        std::fs::read_to_string(&p.bin).unwrap(),
        "#!/bin/sh\necho OLD APP\n"
    );
    assert_eq!(std::fs::read_to_string(&p.plist).unwrap(), old_plist);
}

#[test]
fn from_release_requires_signed_app() {
    let w = from_world("from-app-unsigned");
    std::fs::write(w.t.join("app-fails-requirement"), "").unwrap();
    let (r, out) = w.run();
    let err = r.unwrap_err();
    assert!(
        err.contains("Vitruvian Desktop Relay.app")
            && err.contains("app failed to satisfy")
            && err.contains("TEAM123456"),
        "{err}"
    );
    assert!(err.contains("keeps running"), "{err}");
    assert!(!out.contains("Installed"), "{out}");
    let calls = w.calls();
    // Held to the same requirement as vrelay: the team vrelay is signed by.
    let requirement =
        vitruvian_relay_connector::update::developer_id_requirement("TEAM123456").unwrap();
    let app = release_of(&w).join("Vitruvian Desktop Relay.app");
    assert!(
        calls.contains(&format!(
            "codesign --verify --strict -R={requirement} {}\n",
            app.display()
        )),
        "{calls}"
    );
    assert!(!calls.contains("launchctl"), "{calls}");
    assert!(!calls.contains("--force"), "{calls}");
    // Before anything was copied.
    let p = Paths::for_home(&w.home);
    assert!(!p.share.exists(), "nothing was staged");
    assert!(!p.plist.exists() && !p.bridge_json.exists());
}

#[test]
fn from_release_installs_the_signed_app() {
    let w = from_world("from-app-ok");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    assert_new_layout(&p);
    // The release's app, byte for byte (its tree hash is the sealed one).
    assert_eq!(
        crate::payload::tree_hash(&p.app).unwrap(),
        w.install.payload.as_ref().unwrap().app
    );
    assert_eq!(
        std::fs::read_to_string(&p.bin).unwrap(),
        "#!/bin/sh\necho RELEASE\n"
    );
}

#[test]
fn from_takes_only_a_release_folder_with_the_app() {
    let w = from_world("from-no-app");
    std::fs::remove_dir_all(release_of(&w).join("Vitruvian Desktop Relay.app")).unwrap();
    let err = Inputs::from_release_dir(&release_of(&w)).unwrap_err();
    assert!(err.contains("Vitruvian Desktop Relay.app"), "{err}");
    // A link in its place is not taken either.
    std::os::unix::fs::symlink(
        "/Applications",
        release_of(&w).join("Vitruvian Desktop Relay.app"),
    )
    .unwrap();
    let err = Inputs::from_release_dir(&release_of(&w)).unwrap_err();
    assert!(err.contains("Vitruvian Desktop Relay.app"), "{err}");
}

#[test]
fn uninstall_removes_app_and_link() {
    let w = ok_world("app-uninstall");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    assert_new_layout(&p);
    uninstall(
        &w.home,
        &w.install.state_dir,
        UID,
        &w.install.tools,
        &mut Vec::new(),
    )
    .unwrap();
    assert!(std::fs::symlink_metadata(&p.app).is_err());
    assert!(std::fs::symlink_metadata(&p.bin).is_err());
    assert!(!p.share.exists());
    // The plugin was taken out by the installed vrelay, through the link.
    assert!(
        agent_runs(&w)
            .iter()
            .any(|l| l.starts_with("vrelay agents uninstall")),
        "{}",
        w.calls()
    );
}

/// vrelay 0.1.5's updater runs the NEW release's installer as
/// `install --from <dir> [--node <path>]` with `VRELAY_UPDATING=1`, from its
/// own update agent, holding the lock. That invocation, through the same
/// entry point the binary uses, upgrades the 0.1.5 layout to the app.
#[test]
fn a_0_1_5_updater_runs_install_from_into_the_new_layout() {
    let w = ok_world("updater-0-1-5");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    make_0_1_5_layout(&p);
    let dir = release_dir(&w);
    std::fs::write(w.t.join("calls.log"), "").unwrap();
    // The update that runs the installer holds the lock (under the state
    // folder HOME gives), and its update agent is this process's parent.
    let state = w.home.join("Library/Application Support/vrelay");
    std::fs::create_dir_all(&state).unwrap();
    let _held =
        vitruvian_relay_connector::update::lock_waiting(&state, Duration::from_secs(5)).unwrap();
    let home = w.home.clone();
    let env = move |k: &str| -> Option<std::ffi::OsString> {
        match k {
            "HOME" => Some(home.clone().into_os_string()),
            "PATH" => Some("/usr/bin:/bin".into()),
            "VRELAY_UPDATING" => Some("1".into()),
            _ => None,
        }
    };
    let entry = Entry {
        env: &env,
        uid: &|| Ok(UID),
        exe: None,
        tools: w.install.tools.clone(),
        payload: Ok(Some(crate::payload::compute(&dir).unwrap())),
        timing: w.install.timing,
    };
    let args: Vec<String> = vec![
        "--from".into(),
        dir.display().to_string(),
        "--node".into(),
        w.install.node.display().to_string(),
    ];
    let mut out = Vec::new();
    let r = run_install(&args, &entry, &mut out);
    let out = String::from_utf8(out).unwrap();
    r.unwrap_or_else(|e| panic!("{e}\n{out}"));
    assert_new_layout(&p);
    assert_eq!(
        std::fs::read_to_string(&p.bin).unwrap(),
        "#!/bin/sh\necho RELEASE\n"
    );
    let plist = std::fs::read_to_string(&p.plist).unwrap();
    assert_eq!(program(&plist), xml_escape(p.app_bin.to_str().unwrap()));
    let calls = w.calls();
    // Its parent, the update agent, is left running.
    assert!(
        !calls.contains("launchctl bootout gui/501/com.vitruvian.vrelay.update"),
        "{calls}"
    );
    assert!(w.t.join("loaded").exists());
}

#[test]
fn the_install_entry_reads_its_arguments() {
    let env = |k: &str| -> Option<std::ffi::OsString> {
        (k == "HOME").then(|| "/nonexistent-home".into())
    };
    let entry = Entry {
        env: &env,
        uid: &|| Ok(UID),
        exe: None,
        tools: Tools::system(),
        payload: Ok(None),
        timing: Timing::default(),
    };
    let run = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        run_install(&args, &entry, &mut Vec::new()).unwrap_err()
    };
    assert!(run(&["--bogus"]).contains("usage:"));
    assert!(run(&["--from"]).contains("usage:"));
    let err = run(&["--from", "/x", "--unsigned"]);
    assert!(
        err.contains("--from") && err.contains("--unsigned"),
        "{err}"
    );
    // A release carries its own setup app; --setup-app is for a checkout install.
    let err = run(&["--from", "/x", "--setup-app", "/y"]);
    assert!(
        err.contains("--from") && err.contains("--setup-app"),
        "{err}"
    );
    assert!(run(&["--setup-app"]).contains("usage:"));
    // A Bazel build was never sealed: --verify-payload says so.
    let err = run(&["--verify-payload", "/x"]);
    assert!(err.contains("not sealed"), "{err}");
}

// ---- --setup-app: the setup window inside the app ------------------------------

const SETUP_NESTED: &str = "Contents/Helpers/Vitruvian Desktop Relay Setup.app";

/// `ok_world`/`NO_IDENTITY` world whose checkout install is given the setup app.
fn setup_world(name: &str, signed: bool) -> World {
    let mut w = if signed {
        ok_world(name)
    } else {
        let mut w = world(name, NO_IDENTITY, "v22.12.0", 0);
        w.install.unsigned = true;
        w
    };
    w.install.inputs.setup_app = Some(crate::layout::fake_setup_app(
        &w.t.join("setup-src"),
        "arm64",
    ));
    w
}

#[test]
fn a_checkout_install_puts_the_setup_app_in_the_app_and_signs_it_first() {
    let w = setup_world("setup-signed", true);
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    assert_new_layout(&p);
    // It is in the installed app, where `vrelay permissions` will look.
    let exe = p
        .app
        .join(SETUP_NESTED)
        .join("Contents/MacOS/VitruvianDesktopRelaySetup");
    assert!(exe.is_file(), "{}", exe.display());
    let calls = w.calls();
    let built = p
        .share
        .join("Vitruvian Desktop Relay.app.build")
        .join("Vitruvian Desktop Relay.app");
    let nested = built.join(SETUP_NESTED);
    let forced: Vec<&str> = calls.lines().filter(|l| l.contains("--force")).collect();
    assert_eq!(forced.len(), 2, "{calls}");
    // The setup app first: hardened runtime, no entitlements, its identifier.
    assert!(
        forced[0].ends_with(&format!(
            "--identifier dev.vitruvian.vrelay.setup --sign FEDCBA9876543210FEDCBA9876543210FEDCBA98 {}",
            nested.display()
        )) && forced[0].contains("--options runtime")
            && forced[0].contains("--timestamp")
            && !forced[0].contains("--entitlements"),
        "{}",
        forced[0]
    );
    // Then the app that holds it, with its entitlements.
    assert!(
        forced[1].ends_with(&format!(
            "--sign FEDCBA9876543210FEDCBA9876543210FEDCBA98 {}",
            built.display()
        )) && forced[1].contains(" --entitlements ")
            && !forced[1].contains("--identifier"),
        "{}",
        forced[1]
    );
    assert!(
        calls.find("codesign --verify --strict ").unwrap() > calls.find(forced[0]).unwrap(),
        "{calls}"
    );
    // All before anything running was stopped.
    assert!(calls.find(forced[1]).unwrap() < calls.find("launchctl bootout").unwrap());
}

#[test]
fn an_unsigned_checkout_install_signs_the_setup_app_ad_hoc_first() {
    let w = setup_world("setup-unsigned", false);
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    assert_new_layout(&p);
    assert!(p.app.join(SETUP_NESTED).is_dir());
    let calls = w.calls();
    let built = p
        .share
        .join("Vitruvian Desktop Relay.app.build")
        .join("Vitruvian Desktop Relay.app");
    let forced: Vec<&str> = calls.lines().filter(|l| l.contains("--force")).collect();
    assert_eq!(
        forced,
        [
            format!(
                "codesign --force --sign - {}",
                built.join(SETUP_NESTED).display()
            ),
            format!("codesign --force --sign - {}", built.display()),
        ],
        "{calls}"
    );
}

#[test]
fn a_checkout_install_without_the_flag_has_no_setup_app() {
    let w = ok_world("setup-none");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    assert_new_layout(&p);
    assert!(!p.app.join("Contents/Helpers").exists());
    assert_eq!(
        w.calls().lines().filter(|l| l.contains("--force")).count(),
        1
    );
}

#[test]
fn a_setup_app_that_is_not_one_stops_the_install_before_anything_is_touched() {
    let mut w = setup_world("setup-bad", true);
    w.install.inputs.setup_app = Some(w.t.join("nowhere.zip"));
    let (r, out) = w.run();
    let err = r.unwrap_err();
    assert!(err.contains("nowhere.zip"), "{err}");
    assert!(!out.contains("Installed"), "{out}");
    let calls = w.calls();
    assert!(!calls.contains("launchctl bootout"), "{calls}");
    assert!(!calls.contains("--force"), "{calls}");
    let p = Paths::for_home(&w.home);
    assert!(std::fs::symlink_metadata(&p.app).is_err());
    assert!(
        !p.share.join("Vitruvian Desktop Relay.app.build").exists(),
        "the half-built app was left"
    );
}

/// A release folder whose app holds the setup app, sealed as `package` would.
fn from_world_with_setup(name: &str) -> World {
    let mut w = ok_world(name);
    let dir = release_dir(&w);
    crate::bundle::place_setup_app(
        &dir.join("Vitruvian Desktop Relay.app"),
        &crate::layout::fake_setup_app(&w.t.join("setup-src"), "arm64"),
    )
    .unwrap();
    w.install.inputs = Inputs::from_release_dir(&dir).unwrap();
    w.install.from_release = true;
    w.install.payload = Some(crate::payload::compute(&dir).unwrap());
    w
}

#[test]
fn from_installs_a_release_with_the_setup_app_and_checks_it_like_the_app() {
    let w = from_world_with_setup("from-setup-ok");
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    assert_new_layout(&p);
    assert!(p.app.join(SETUP_NESTED).is_dir());
    // The app as sealed, nested app and all.
    assert_eq!(
        crate::payload::tree_hash(&p.app).unwrap(),
        w.install.payload.as_ref().unwrap().app
    );
    let calls = w.calls();
    assert!(!calls.contains("--force"), "{calls}");
    let requirement =
        vitruvian_relay_connector::update::developer_id_requirement("TEAM123456").unwrap();
    let nested = release_of(&w)
        .join("Vitruvian Desktop Relay.app")
        .join(SETUP_NESTED);
    assert!(
        calls.contains(&format!(
            "codesign --verify --strict -R={requirement} {}\n",
            nested.display()
        )),
        "{calls}"
    );
}

#[test]
fn from_refuses_a_release_whose_setup_app_was_swapped_after_sealing() {
    let w = from_world_with_setup("from-setup-swapped");
    let exe = release_of(&w)
        .join("Vitruvian Desktop Relay.app")
        .join(SETUP_NESTED)
        .join("Contents/MacOS/VitruvianDesktopRelaySetup");
    std::fs::write(&exe, "swapped").unwrap();
    let err = w.run().0.unwrap_err();
    assert!(err.contains("does not match"), "{err}");
    assert!(!w.calls().contains("launchctl"), "{}", w.calls());
}

// ---- A failure at every step of moving the new copy in -----------------------

/// Makes [`finish`] fail at `step` on this thread until dropped.
struct FailAt;

impl FailAt {
    fn set(step: &'static str) -> FailAt {
        FAIL_AT.with(|f| f.set(Some(step)));
        FailAt
    }
}

impl Drop for FailAt {
    fn drop(&mut self) {
        FAIL_AT.with(|f| f.set(None));
    }
}

/// Where the install is made to fail, after the old agent was stopped.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// The new app is in place; `vrelay` (moved aside) is not linked yet.
    Link,
    /// The app, the link and `node_modules` are in, and the new
    /// `bridge.json` is written; the plist is next.
    Bridge,
    /// All that and `bridge.json`; moving the plist in fails (the fake
    /// `launchctl bootout` makes the staged plist go missing).
    Plist,
}

/// What was there before the failed install.
#[derive(Debug, Clone, Copy)]
enum Previous {
    /// vrelay 0.1.5: a plain `vrelay` file, no app.
    PlainFile,
    /// An older app and the link to it.
    AppAndLink,
}

fn fail_at_step(step: Step, previous: Previous) {
    let name = format!("step-{step:?}-{previous:?}").to_lowercase();
    let w = ok_world(&name);
    w.run().0.unwrap();
    let p = Paths::for_home(&w.home);
    match previous {
        Previous::PlainFile => make_0_1_5_layout(&p),
        Previous::AppAndLink => {
            std::fs::write(&p.app_bin, "#!/bin/sh\necho OLD APP\n").unwrap();
            std::fs::write(p.app.join("Contents/Resources/old-marker"), "old").unwrap();
        }
    }
    std::fs::write(p.node_modules.join("old-marker"), "old").unwrap();
    // The old bridge.json and plist differ from what the new install writes.
    std::fs::write(&p.bridge_json, "{\"old\": true}\n").unwrap();
    let old_plist = format!(
        "{}<!-- old -->\n",
        std::fs::read_to_string(&p.plist).unwrap()
    );
    std::fs::write(&p.plist, &old_plist).unwrap();
    std::fs::write(w.t.join("calls.log"), "").unwrap();
    let _fail = match step {
        Step::Link => Some(FailAt::set("link")),
        Step::Bridge => Some(FailAt::set("bridge")),
        Step::Plist => {
            std::fs::write(w.t.join("lose-staged-plist"), "").unwrap();
            None
        }
    };
    let err = w.run().0.unwrap_err();
    let what = format!("{step:?} from {previous:?}");
    assert!(
        err.contains("previous vrelay is back and running again"),
        "{what}: {err}"
    );
    match step {
        Step::Link | Step::Bridge => assert!(err.contains("injected failure"), "{what}: {err}"),
        Step::Plist => assert!(err.contains("into place"), "{what}: {err}"),
    }
    // Exactly the previous layout and bytes, with nothing .old or .new left.
    match previous {
        Previous::PlainFile => {
            assert_eq!(share_names(&p), OLD_LAYOUT, "{what}");
            assert!(
                std::fs::symlink_metadata(&p.bin)
                    .unwrap()
                    .file_type()
                    .is_file(),
                "{what}"
            );
            assert_eq!(
                std::fs::read_to_string(&p.bin).unwrap(),
                "#!/bin/sh\necho OLD\n",
                "{what}"
            );
            assert!(std::fs::symlink_metadata(&p.app).is_err(), "{what}");
        }
        Previous::AppAndLink => {
            assert_new_layout(&p);
            assert_eq!(
                std::fs::read_to_string(&p.bin).unwrap(),
                "#!/bin/sh\necho OLD APP\n",
                "{what}"
            );
            assert!(
                p.app.join("Contents/Resources/old-marker").exists(),
                "{what}"
            );
        }
    }
    assert!(p.node_modules.join("old-marker").exists(), "{what}");
    assert_eq!(
        std::fs::read_to_string(&p.bridge_json).unwrap(),
        "{\"old\": true}\n",
        "{what}"
    );
    assert_eq!(
        std::fs::read_to_string(&p.plist).unwrap(),
        old_plist,
        "{what}"
    );
    // The old agent was stopped, then loaded again, once, by the roll back.
    let calls = w.calls();
    let load = format!("launchctl bootstrap gui/{UID} {}\n", p.plist.display());
    assert_eq!(calls.matches(&load).count(), 1, "{what}: {calls}");
    // Two bootouts: the installer's, then the roll back's own (whatever
    // half-loaded), and that second one comes before the old agent loads.
    let bootout = "launchctl bootout gui/501/com.vitruvian.vrelay\n";
    let bootouts: Vec<usize> = calls.match_indices(bootout).map(|(i, _)| i).collect();
    assert_eq!(bootouts.len(), 2, "{what}: {calls}");
    assert!(bootouts[1] < calls.find(&load).unwrap(), "{what}: {calls}");
    assert!(w.t.join("loaded").exists(), "{what}");
}

#[test]
fn rollback_after_the_app_is_in_but_before_the_link() {
    fail_at_step(Step::Link, Previous::PlainFile);
    fail_at_step(Step::Link, Previous::AppAndLink);
}

#[test]
fn rollback_after_the_link_at_bridge_json() {
    fail_at_step(Step::Bridge, Previous::PlainFile);
    fail_at_step(Step::Bridge, Previous::AppAndLink);
}

#[test]
fn rollback_after_the_link_at_the_plist() {
    fail_at_step(Step::Plist, Previous::PlainFile);
    fail_at_step(Step::Plist, Previous::AppAndLink);
}
