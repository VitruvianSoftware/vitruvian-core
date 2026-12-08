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

//! devtool end to end, against fake `npm`, `brew` and tool binaries.
//!
//! Each test builds a scratch machine under `TEST_TMPDIR`: fake npm prefixes
//! laid out like a real one (`bin/npm`, `bin/codex` linking into
//! `lib/node_modules/@openai/codex`), a fake `brew`, and a PATH that holds only
//! those and `/usr/bin:/bin`. The real binary runs with that PATH and a scratch
//! HOME, so nothing here can touch the real system. Every fake package manager
//! appends what it was asked to a log, which the tests read back.

use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin_path() -> PathBuf {
    let rel = std::env::var("DEVTOOL_BIN").expect("DEVTOOL_BIN is set by the BUILD rule");
    std::env::current_dir().unwrap().join(rel)
}

fn write_exec(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(path);
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

const FAKE_NPM: &str = r#"#!/bin/sh
P=$(cd "$(dirname "$0")/.." && pwd -P)
echo "npm[$P] $*" >> "$DEVTOOL_LOG"
verb=$1
case "$verb" in
view) echo "$FAKE_LATEST" ;;
install|uninstall)
  # Insist that devtool names this npm's own prefix.
  seen=
  prev=
  for a in "$@"; do
    [ "$prev" = "--prefix" ] && seen=$a
    prev=$a
  done
  if [ "$seen" != "$P" ]; then
    echo "npm error wrong prefix: wanted $P, got '$seen'" >&2
    exit 1
  fi
  D=${P:?}/lib/node_modules/@openai/codex
  if [ "$verb" = uninstall ]; then
    rm -rf "${D:?}"
    rm -f "${P:?}/bin/codex"
    exit 0
  fi
  if [ -n "$FAKE_NPM_FAIL" ]; then
    echo "npm error fake failure" >&2
    exit 1
  fi
  for a in "$@"; do last=$a; done
  ver=${last##*@}
  mkdir -p "$D/bin"
  printf '%s' "$ver" > "$D/VERSION"
  printf '{"name":"@openai/codex","version":"%s"}' "$ver" > "$D/package.json"
  rm -f "${D:?}/BROKEN"
  [ -n "$FAKE_STAY_BROKEN" ] && touch "$D/BROKEN"
  cat > "$D/bin/codex.js" <<SCRIPT
#!/bin/sh
PKG=$D
if [ -f "\$PKG/BROKEN" ]; then
  echo "Error: spawn \$PKG/node_modules/@openai/codex-darwin-arm64/vendor/codex ENOENT" >&2
  exit 1
fi
echo "codex-cli \$(cat "\$PKG/VERSION")"
SCRIPT
  chmod +x "$D/bin/codex.js"
  ln -sf ../lib/node_modules/@openai/codex/bin/codex.js "$P/bin/codex"
  ;;
esac
"#;

const FAKE_DECOY_NPM: &str = r#"#!/bin/sh
echo "DECOY npm $*" >> "$DEVTOOL_LOG"
echo "decoy npm must never run" >&2
exit 1
"#;

/// A scratch machine.
struct World {
    root: PathBuf,
    log: PathBuf,
    path: Vec<PathBuf>,
}

impl World {
    fn new(tag: &str) -> World {
        let root = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join(tag);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        World {
            log: root.join("log.txt"),
            root,
            path: Vec::new(),
        }
    }

    /// An npm prefix holding a codex at `version`, working or broken, and put
    /// next on PATH.
    fn npm_prefix(&mut self, name: &str, version: &str, broken: bool) -> PathBuf {
        let prefix = self.root.join(name);
        write_exec(&prefix.join("bin/npm"), FAKE_NPM);
        let d = prefix.join("lib/node_modules/@openai/codex");
        std::fs::create_dir_all(d.join("bin")).unwrap();
        std::fs::write(d.join("VERSION"), version).unwrap();
        std::fs::write(
            d.join("package.json"),
            format!(r#"{{"name":"@openai/codex","version":"{version}"}}"#),
        )
        .unwrap();
        if broken {
            std::fs::write(d.join("BROKEN"), "").unwrap();
        }
        write_exec(
            &d.join("bin/codex.js"),
            &format!(
                "#!/bin/sh\nPKG={}\nif [ -f \"$PKG/BROKEN\" ]; then\n  echo \"Error: spawn $PKG/node_modules/@openai/codex-darwin-arm64/vendor/codex ENOENT\" >&2\n  exit 1\nfi\necho \"codex-cli $(cat \"$PKG/VERSION\")\"\n",
                d.display()
            ),
        );
        symlink(
            "../lib/node_modules/@openai/codex/bin/codex.js",
            prefix.join("bin/codex"),
        )
        .unwrap();
        self.path.push(prefix.join("bin"));
        prefix
    }

    /// A directory with an `npm` that fails the test if anything runs it.
    fn decoy_npm_first(&mut self) {
        let dir = self.root.join("decoy");
        write_exec(&dir.join("npm"), FAKE_DECOY_NPM);
        self.path.insert(0, dir);
    }

    /// A fake brew plus a tool binary on PATH. `printed_now` is what the tool
    /// prints today; `printed_after` is what it prints once brew has run.
    fn brew_tool(
        &mut self,
        bin: &str,
        printed_now: &str,
        printed_after: &str,
        installed: &str,
        latest: &str,
        broken: bool,
    ) {
        let dir = self.root.join("brewbin");
        write_exec(
            &dir.join("brew"),
            &format!(
                r#"#!/bin/sh
echo "brew $*" >> "$DEVTOOL_LOG"
case "$1" in
info)
  case "$*" in
  *--cask*) echo '{{"formulae":[],"casks":[{{"token":"claude-code@latest","version":"{latest}","installed":"{installed}"}}]}}' ;;
  *) echo '{{"formulae":[{{"name":"opencode","versions":{{"stable":"{latest}"}},"installed":[{{"version":"{installed}"}}]}}],"casks":[]}}' ;;
  esac ;;
install|upgrade|reinstall)
  printf '#!/bin/sh\necho "%s"\n' "{printed_after}" > "{dir}/{bin}"
  chmod +x "{dir}/{bin}" ;;
esac
"#,
                dir = dir.display(),
                bin = bin,
                latest = latest,
                installed = installed,
                printed_after = printed_after,
            ),
        );
        let body = if broken {
            "#!/bin/sh\necho 'dyld: Library not loaded' >&2\nexit 134\n".to_string()
        } else {
            format!("#!/bin/sh\necho \"{printed_now}\"\n")
        };
        write_exec(&dir.join(bin), &body);
        if !self.path.contains(&dir) {
            self.path.push(dir);
        }
    }

    /// Fake `uv` and `curl` on PATH, optionally with `google-colab-cli`
    /// already installed under `<root>/uv/tools/google-colab-cli`.
    fn uv_tool(&mut self, installed: Option<(&str, bool)>, latest: &str) -> PathBuf {
        let dir = self.root.join("uvbin");
        let tools_dir = self.root.join("uv/tools");
        let pkg_dir = tools_dir.join("google-colab-cli");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&tools_dir).unwrap();

        write_exec(
            &dir.join("curl"),
            &format!(
                r#"#!/bin/sh
echo "curl $*" >> "$DEVTOOL_LOG"
echo '{{"info":{{"name":"google-colab-cli","version":"{latest}","yanked":false}}}}'
"#
            ),
        );

        write_exec(
            &dir.join("uv"),
            &format!(
                r#"#!/bin/sh
echo "uv[$(pwd -P)] $*" >> "$DEVTOOL_LOG"
case "$1 $2" in
"tool list")
  if [ -f "{pkg_dir}/VERSION" ]; then
    echo "google-colab-cli v$(cat "{pkg_dir}/VERSION") ({pkg_dir})"
    echo "- colab ({dir}/colab)"
  else
    echo "No tools installed"
  fi
  ;;
"tool install")
  if [ -n "$FAKE_UV_FAIL" ]; then
    echo "uv error fake failure" >&2
    exit 1
  fi
  for a in "$@"; do last=$a; done
  case "$last" in
    *==*) ver=${{last##*==}} ;;
    *) ver="{latest}" ;;
  esac
  mkdir -p "{pkg_dir}/bin"
  printf '%s' "$ver" > "{pkg_dir}/VERSION"
  rm -f "{pkg_dir}/BROKEN"
  [ -n "$FAKE_STAY_BROKEN" ] && touch "{pkg_dir}/BROKEN"
  cat > "{pkg_dir}/bin/colab" <<'SCRIPT'
#!/bin/sh
PKG="{pkg_dir}"
if [ -f "$PKG/BROKEN" ]; then
  echo "ModuleNotFoundError: No module named 'colab_cli'" >&2
  exit 1
fi
if [ "$1" = "version" ]; then
  echo "Version: $(cat "$PKG/VERSION")"
else
  echo "unexpected flag: $*" >&2
  exit 2
fi
SCRIPT
  chmod +x "{pkg_dir}/bin/colab"
  ln -sf "{pkg_dir}/bin/colab" "{dir}/colab"
  ;;
*)
  echo "unexpected uv args: $*" >&2
  exit 1
  ;;
esac
"#,
                pkg_dir = pkg_dir.display(),
                dir = dir.display(),
                latest = latest,
            ),
        );

        if let Some((ver, broken)) = installed {
            std::fs::create_dir_all(pkg_dir.join("bin")).unwrap();
            std::fs::write(pkg_dir.join("VERSION"), ver).unwrap();
            if broken {
                std::fs::write(pkg_dir.join("BROKEN"), "").unwrap();
            }
            write_exec(
                &pkg_dir.join("bin/colab"),
                &format!(
                    r#"#!/bin/sh
PKG="{}"
if [ -f "$PKG/BROKEN" ]; then
  echo "ModuleNotFoundError: No module named 'colab_cli'" >&2
  exit 1
fi
if [ "$1" = "version" ]; then
  echo "Version: $(cat "$PKG/VERSION")"
else
  echo "unexpected flag: $*" >&2
  exit 2
fi
"#,
                    pkg_dir.display()
                ),
            );
            symlink(pkg_dir.join("bin/colab"), dir.join("colab")).unwrap();
        }

        if !self.path.contains(&dir) {
            self.path.push(dir);
        }
        pkg_dir
    }

    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Out {
        let mut path = self.path.clone();
        path.push(PathBuf::from("/usr/bin"));
        path.push(PathBuf::from("/bin"));
        let mut cmd = Command::new(bin_path());
        cmd.args(args)
            .env_clear()
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("HOME", self.root.join("home"))
            .env("DEVTOOL_LOG", &self.log)
            .env("FAKE_LATEST", "0.173.0");
        for (k, v) in env {
            cmd.env(k, v);
        }
        let o = cmd.output().unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
}

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Out {
    fn all(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }
}

fn codex_version(prefix: &Path) -> String {
    std::fs::read_to_string(prefix.join("lib/node_modules/@openai/codex/VERSION")).unwrap()
}

fn is_broken(prefix: &Path) -> bool {
    prefix
        .join("lib/node_modules/@openai/codex/BROKEN")
        .exists()
}

#[test]
fn status_reports_a_copy_that_does_not_run_as_broken() {
    let mut w = World::new("status-broken");
    let a = w.npm_prefix("a", "0.125.0", true);
    let o = w.run(&["status", "codex"], &[]);
    assert_eq!(o.code, 1, "{}", o.all());
    let line = o
        .stdout
        .lines()
        .find(|l| l.contains(&a.join("bin/codex").display().to_string()))
        .unwrap_or_else(|| panic!("no line for the copy:\n{}", o.stdout));
    assert!(line.contains("BROKEN"), "{line}");
    assert!(
        line.trim_start().starts_with('*'),
        "the first copy is the one that runs: {line}"
    );
    assert!(
        o.stdout.contains("ENOENT"),
        "the exact error is shown:\n{}",
        o.stdout
    );
    assert!(o.stdout.contains("verdict: BROKEN"), "{}", o.stdout);
    assert!(
        o.stdout.contains("latest available: 0.173.0"),
        "{}",
        o.stdout
    );
}

#[test]
fn a_copy_that_prints_a_version_but_exits_nonzero_is_still_broken() {
    let mut w = World::new("status-nonzero");
    let a = w.npm_prefix("a", "0.173.0", false);
    write_exec(
        &a.join("lib/node_modules/@openai/codex/bin/codex.js"),
        "#!/bin/sh\necho 'codex-cli 0.173.0'\necho 'segfault' >&2\nexit 139\n",
    );
    let o = w.run(&["status", "codex"], &[]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(o.stdout.contains("verdict: BROKEN"), "{}", o.stdout);
    assert!(o.stdout.contains("exited 139"), "{}", o.stdout);
}

#[test]
fn status_is_clean_when_the_copy_that_runs_is_current() {
    let mut w = World::new("status-ok");
    w.npm_prefix("a", "0.173.0", false);
    let o = w.run(&["status", "codex"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("verdict: OK"), "{}", o.stdout);
}

#[test]
fn status_flags_a_broken_extra_copy_and_an_outdated_one() {
    let mut w = World::new("status-extra");
    w.npm_prefix("a", "0.173.0", false);
    let b = w.npm_prefix("b", "0.125.0", true);
    let o = w.run(&["status", "codex"], &[]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(o.stdout.contains("verdict: OK"), "{}", o.stdout);
    let line = o
        .stdout
        .lines()
        .find(|l| l.contains(&b.join("bin/codex").display().to_string()))
        .unwrap();
    assert!(
        line.contains("BROKEN") && line.contains("package 0.125.0"),
        "{line}"
    );
    assert!(o.stdout.contains("left alone"), "{}", o.stdout);

    let mut w = World::new("status-outdated");
    w.npm_prefix("a", "0.125.0", false);
    let o = w.run(&["status", "codex"], &[]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(o.stdout.contains("OUTDATED"), "{}", o.stdout);
}

#[test]
fn status_without_a_name_covers_every_tool_and_ignores_ones_not_installed() {
    let mut w = World::new("status-all");
    w.npm_prefix("a", "0.173.0", false);
    let o = w.run(&["status"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    for t in ["codex", "opencode", "claude", "colab"] {
        assert!(
            o.stdout.contains(&format!("{t}  (")),
            "{t} missing:\n{}",
            o.stdout
        );
    }
    assert!(o.stdout.contains("not installed"), "{}", o.stdout);
}

#[test]
fn repair_runs_the_npm_that_owns_the_copy_that_runs() {
    let mut w = World::new("repair-owner");
    w.decoy_npm_first();
    let a = w.npm_prefix("a", "0.125.0", true);
    let b = w.npm_prefix("b", "0.125.0", true);
    let o = w.run(&["install", "codex"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = w.log();
    assert!(
        !log.contains("DECOY"),
        "the first npm on PATH was used:\n{log}"
    );
    let (a_dir, b_dir) = (a.display(), b.display());
    assert!(
        !log.contains("uninstall"),
        "a repair never uninstalls:\n{log}"
    );
    assert!(
        log.contains(&format!(
            "npm[{a_dir}] install -g --force --prefix {a_dir} @openai/codex@0.173.0"
        )),
        "{log}"
    );
    assert!(!log.contains(&format!("npm[{b_dir}] install")), "{log}");
    assert_eq!(codex_version(&a), "0.173.0");
    assert!(!is_broken(&a));
    // The other copy is only mentioned, not touched.
    assert!(is_broken(&b));
    assert_eq!(codex_version(&b), "0.125.0");
    assert!(o.stdout.contains("other copy, left alone"), "{}", o.stdout);
    assert!(
        o.stdout.contains("BROKEN; add --all-copies"),
        "{}",
        o.stdout
    );
    // The exact command is printed before it runs.
    assert!(
        o.stdout.contains(&format!(
            "+ PATH={a_dir}/bin:$PATH {a_dir}/bin/npm install -g --force --prefix {a_dir} @openai/codex@0.173.0"
        )),
        "{}",
        o.stdout
    );
    assert!(
        o.stdout.contains("ok: codex 0.173.0 runs from"),
        "{}",
        o.stdout
    );
}

#[test]
fn all_copies_repairs_each_npm_prefix_with_its_own_npm() {
    let mut w = World::new("all-copies");
    let a = w.npm_prefix("a", "0.173.0", false);
    let b = w.npm_prefix("b", "0.125.0", true);
    let o = w.run(&["install", "codex", "--all-copies"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = w.log();
    // a was fine and is left alone; b is repaired by b's npm.
    assert!(
        !log.contains(&format!("npm[{}] install", a.display())),
        "{log}"
    );
    assert!(
        log.contains(&format!(
            "npm[{0}] install -g --force --prefix {0} @openai/codex@0.173.0",
            b.display()
        )),
        "{log}"
    );
    assert!(!is_broken(&b));
    assert_eq!(codex_version(&b), "0.173.0");
}

#[test]
fn a_name_not_on_the_allowlist_is_refused_with_how_to_add_it() {
    let mut w = World::new("refuse");
    w.npm_prefix("a", "0.173.0", false);
    for args in [
        &["install", "left-pad"][..],
        &["upgrade", "left-pad"],
        &["status", "left-pad"],
    ] {
        let o = w.run(args, &[]);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert!(o.stderr.contains("not on the allowlist"), "{}", o.stderr);
        assert!(
            o.stderr.contains("tools/devtool/tools.json"),
            "{}",
            o.stderr
        );
        assert!(
            o.stderr.contains("codex"),
            "it lists the known tools: {}",
            o.stderr
        );
    }
    assert_eq!(w.log(), "", "nothing was run");
}

#[test]
fn dry_run_prints_the_commands_and_changes_nothing() {
    let mut w = World::new("dry-run");
    let a = w.npm_prefix("a", "0.125.0", true);
    let o = w.run(&["install", "codex", "--dry-run"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.stdout.contains("uninstall"), "{}", o.stdout);
    assert!(
        o.stdout.contains("install -g --force --prefix"),
        "{}",
        o.stdout
    );
    assert!(o.stdout.contains("@openai/codex@0.173.0"), "{}", o.stdout);
    assert!(o.stdout.contains("dry run"), "{}", o.stdout);
    // It may ask the registry for the latest version, and nothing else.
    for line in w.log().lines() {
        assert!(line.contains(" view "), "dry run ran: {line}");
    }
    assert!(is_broken(&a));
    assert_eq!(codex_version(&a), "0.125.0");
}

#[test]
fn dry_run_with_brew_runs_no_brew_upgrade() {
    let mut w = World::new("dry-run-brew");
    w.brew_tool(
        "opencode",
        "opencode v2.3.2",
        "opencode v2.4.3",
        "2.3.2",
        "2.4.3",
        false,
    );
    let o = w.run(&["upgrade", "opencode", "--dry-run"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("brew upgrade opencode"), "{}", o.stdout);
    assert!(!w.log().contains("brew upgrade"), "{}", w.log());
}

#[test]
fn a_failed_check_after_the_install_is_reported_with_the_exact_error() {
    let mut w = World::new("verify-fails");
    let a = w.npm_prefix("a", "0.125.0", true);
    let o = w.run(&["install", "codex"], &[("FAKE_STAY_BROKEN", "1")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("still fails"), "{}", o.stderr);
    assert!(
        o.stderr.contains("Error: spawn") && o.stderr.contains("ENOENT"),
        "the tool's own error is shown:\n{}",
        o.stderr
    );
    assert!(!o.stdout.contains("ok: "), "{}", o.stdout);
    assert!(is_broken(&a));
}

#[test]
fn a_failing_package_manager_stops_the_run_and_shows_its_output() {
    let mut w = World::new("npm-fails");
    w.npm_prefix("a", "0.125.0", false);
    let o = w.run(&["upgrade", "codex"], &[("FAKE_NPM_FAIL", "1")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("npm error fake failure"), "{}", o.stderr);
    assert!(o.stderr.contains("failed (exit 1)"), "{}", o.stderr);
}

#[test]
fn a_failed_repair_of_a_broken_copy_leaves_it_exactly_as_it_was() {
    let mut w = World::new("repair-fails");
    let a = w.npm_prefix("a", "0.125.0", true);
    let o = w.run(&["install", "codex"], &[("FAKE_NPM_FAIL", "1")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("npm error fake failure"), "{}", o.stderr);
    // Nothing was removed first, so the copy is still there to look at.
    assert!(!w.log().contains("uninstall"), "{}", w.log());
    assert_eq!(codex_version(&a), "0.125.0");
    assert!(is_broken(&a));
    assert!(a.join("bin/codex").exists());
    // And the message says so, in plain words, with the next step.
    assert!(
        o.stderr.contains("nothing was uninstalled"),
        "the failure should say the old copy was left alone:\n{}",
        o.stderr
    );
    assert!(o.stderr.contains("devtool -- status codex"), "{}", o.stderr);
}

#[test]
fn a_failed_force_reinstall_leaves_a_working_tool_working() {
    let mut w = World::new("force-fails");
    let a = w.npm_prefix("a", "0.173.0", false);
    let o = w.run(&["install", "codex", "--force"], &[("FAKE_NPM_FAIL", "1")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!w.log().contains("uninstall"), "{}", w.log());
    assert!(o.stderr.contains("nothing was uninstalled"), "{}", o.stderr);
    // The tool still runs, and status agrees.
    let s = w.run(&["status", "codex"], &[]);
    assert_eq!(s.code, 0, "{}", s.all());
    assert!(s.stdout.contains("verdict: OK"), "{}", s.stdout);
    assert_eq!(codex_version(&a), "0.173.0");
}

#[test]
fn a_current_working_tool_is_skipped_unless_forced() {
    let mut w = World::new("current");
    let a = w.npm_prefix("a", "0.173.0", false);
    let o = w.run(&["install", "codex"], &[]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(o.stdout.contains("Nothing to do"), "{}", o.stdout);
    assert!(!w.log().contains(" install -g"), "{}", w.log());

    let o = w.run(&["install", "codex", "--force"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = w.log();
    assert!(!log.contains("uninstall"), "{log}");
    assert!(
        log.contains(&format!("npm[{}] install", a.display())),
        "{log}"
    );
}

#[test]
fn a_pinned_version_is_installed_exactly_without_asking_the_registry() {
    let mut w = World::new("pin");
    let a = w.npm_prefix("a", "0.173.0", false);
    let o = w.run(&["install", "codex", "--version", "0.100.0"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(w.log().contains("@openai/codex@0.100.0"), "{}", w.log());
    assert!(!w.log().contains(" view "), "{}", w.log());
    assert_eq!(codex_version(&a), "0.100.0");
}

#[test]
fn upgrade_moves_a_working_but_old_copy_without_uninstalling_it() {
    let mut w = World::new("upgrade");
    let a = w.npm_prefix("a", "0.125.0", false);
    let o = w.run(&["upgrade", "codex"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!w.log().contains("uninstall"), "{}", w.log());
    assert_eq!(codex_version(&a), "0.173.0");
}

#[test]
fn upgrade_of_a_tool_that_is_not_installed_says_to_use_install() {
    let w = World::new("upgrade-missing");
    let o = w.run(&["upgrade", "codex"], &[]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("devtool -- install codex"),
        "{}",
        o.stderr
    );
}

#[test]
fn upgrade_all_skips_what_is_not_installed() {
    let mut w = World::new("upgrade-all");
    let a = w.npm_prefix("a", "0.125.0", false);
    let o = w.run(&["upgrade", "--all"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains("opencode: not installed, skipped"),
        "{}",
        o.stdout
    );
    assert_eq!(codex_version(&a), "0.173.0");
}

#[test]
fn a_formula_is_upgraded_with_brew_and_verified() {
    let mut w = World::new("brew-formula");
    w.brew_tool(
        "opencode",
        "opencode v2.3.2",
        "opencode v2.4.3",
        "2.3.2",
        "2.4.3",
        false,
    );
    let o = w.run(&["upgrade", "opencode"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(w.log().contains("brew upgrade opencode"), "{}", w.log());
    assert!(o.stdout.contains("ok: opencode 2.4.3 runs"), "{}", o.stdout);
}

#[test]
fn a_broken_cask_is_reinstalled_with_brew() {
    let mut w = World::new("brew-cask");
    w.brew_tool(
        "claude",
        "unused",
        "2.1.334 (Claude Code)",
        "2.1.331",
        "2.1.334",
        true,
    );
    let o = w.run(&["install", "claude"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        w.log().contains("brew reinstall --cask claude-code@latest"),
        "{}",
        w.log()
    );
}

#[test]
fn brew_tools_cannot_be_pinned() {
    let mut w = World::new("brew-pin");
    w.brew_tool(
        "opencode",
        "opencode v2.3.2",
        "opencode v2.4.3",
        "2.3.2",
        "2.4.3",
        false,
    );
    let o = w.run(&["install", "opencode", "--version", "1.0.0"], &[]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("cannot install an exact version"),
        "{}",
        o.stderr
    );
}

#[test]
fn list_shows_each_tool_and_how_it_is_installed() {
    let w = World::new("list");
    let o = w.run(&["list"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains("codex") && o.stdout.contains("@openai/codex"),
        "{}",
        o.stdout
    );
    assert!(o.stdout.contains("npm global package"), "{}", o.stdout);
    assert!(o.stdout.contains("Homebrew cask"), "{}", o.stdout);
    assert!(
        o.stdout.contains("colab")
            && o.stdout.contains("google-colab-cli")
            && o.stdout.contains("uv Python tool"),
        "{}",
        o.stdout
    );
}

#[test]
fn uv_tool_fresh_install_runs_in_home_and_verifies_colab_version() {
    let mut w = World::new("uv-install");
    let pkg_dir = w.uv_tool(None, "0.8.1");
    let o = w.run(&["install", "colab"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let home = std::fs::canonicalize(w.root.join("home")).unwrap();
    let log = w.log();
    assert!(
        log.contains(&format!(
            "uv[{}] tool install google-colab-cli",
            home.display()
        )),
        "{log}"
    );
    assert!(!log.contains("uninstall"), "{log}");
    assert_eq!(
        std::fs::read_to_string(pkg_dir.join("VERSION")).unwrap(),
        "0.8.1"
    );
    assert!(
        o.stdout.contains("ok: colab 0.8.1 runs from"),
        "{}",
        o.stdout
    );
}

#[test]
fn uv_tool_upgrade_uses_upgrade_flag_without_uninstalling() {
    let mut w = World::new("uv-upgrade");
    let pkg_dir = w.uv_tool(Some(("0.7.0", false)), "0.8.1");
    let o = w.run(&["upgrade", "colab"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = w.log();
    assert!(
        log.contains("tool install --upgrade google-colab-cli"),
        "{log}"
    );
    assert!(!log.contains("uninstall"), "{log}");
    assert_eq!(
        std::fs::read_to_string(pkg_dir.join("VERSION")).unwrap(),
        "0.8.1"
    );
    assert!(
        o.stdout.contains("ok: colab 0.8.1 runs from"),
        "{}",
        o.stdout
    );
}

#[test]
fn uv_tool_broken_copy_is_repaired_with_force_and_status_reports_package_version() {
    let mut w = World::new("uv-broken");
    let pkg_dir = w.uv_tool(Some(("0.8.0", true)), "0.8.1");
    let st = w.run(&["status", "colab"], &[]);
    assert_eq!(st.code, 1, "{}", st.all());
    assert!(st.stdout.contains("BROKEN"), "{}", st.stdout);
    assert!(st.stdout.contains("package 0.8.0"), "{}", st.stdout);
    assert!(st.stdout.contains("ModuleNotFoundError"), "{}", st.stdout);

    let o = w.run(&["install", "colab"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = w.log();
    assert!(
        log.contains("tool install --force --upgrade google-colab-cli"),
        "{log}"
    );
    assert!(!log.contains("uninstall"), "{log}");
    assert_eq!(
        std::fs::read_to_string(pkg_dir.join("VERSION")).unwrap(),
        "0.8.1"
    );
}

#[test]
fn uv_tool_pinned_version_skips_pypi_and_installs_exact_pin() {
    let mut w = World::new("uv-pin");
    let pkg_dir = w.uv_tool(Some(("0.8.1", false)), "0.8.1");
    let o = w.run(&["install", "colab", "--version", "0.8.0"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = w.log();
    assert!(
        !log.contains("curl "),
        "pinned install must not query PyPI: {log}"
    );
    assert!(
        log.contains("tool install --force google-colab-cli==0.8.0"),
        "{log}"
    );
    assert_eq!(
        std::fs::read_to_string(pkg_dir.join("VERSION")).unwrap(),
        "0.8.0"
    );
}

#[test]
fn uv_tool_dry_run_queries_pypi_only_and_changes_nothing() {
    let mut w = World::new("uv-dry-run");
    let pkg_dir = w.uv_tool(Some(("0.7.0", false)), "0.8.1");
    let o = w.run(&["upgrade", "colab", "--dry-run"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout
            .contains("uv tool install --upgrade google-colab-cli"),
        "{}",
        o.stdout
    );
    assert!(o.stdout.contains("dry run"), "{}", o.stdout);
    assert!(!w.log().contains("tool install"), "{}", w.log());
    assert_eq!(
        std::fs::read_to_string(pkg_dir.join("VERSION")).unwrap(),
        "0.7.0"
    );
}

#[test]
fn uv_tool_failed_reinstall_leaves_working_copy_working() {
    let mut w = World::new("uv-force-fails");
    let pkg_dir = w.uv_tool(Some(("0.8.1", false)), "0.8.1");
    let o = w.run(&["install", "colab", "--force"], &[("FAKE_UV_FAIL", "1")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!w.log().contains("uninstall"), "{}", w.log());
    assert!(o.stderr.contains("nothing was uninstalled"), "{}", o.stderr);
    let st = w.run(&["status", "colab"], &[]);
    assert_eq!(st.code, 0, "{}", st.all());
    assert!(st.stdout.contains("verdict: OK"), "{}", st.stdout);
    assert_eq!(
        std::fs::read_to_string(pkg_dir.join("VERSION")).unwrap(),
        "0.8.1"
    );
}

#[test]
fn uv_tool_failed_check_after_install_reports_exact_error() {
    let mut w = World::new("uv-verify-fails");
    w.uv_tool(None, "0.8.1");
    let o = w.run(&["install", "colab"], &[("FAKE_STAY_BROKEN", "1")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("still fails"), "{}", o.stderr);
    assert!(o.stderr.contains("ModuleNotFoundError"), "{}", o.stderr);
}
