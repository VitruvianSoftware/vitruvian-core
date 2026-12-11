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

//! `bazel run //apps/suites/vitruvian-relay/connector/scripts:install`:
//! installs `vrelay` as a LaunchAgent for the person running it, the way
//! `apps/mobile/vitruvian-remote/macagent/scripts` installs the remote agent
//! (`render_plist`, `launchctl bootout` / `bootstrap gui/<uid>` / `enable`).
//!
//! What goes where:
//! - `~/.local/share/vrelay/Vitruvian Desktop Relay.app` ([`bundle`]), the app vrelay
//!   runs from, so macOS's privacy dialogs name an app. A checkout install
//!   assembles it around the freshly built `vrelay` and signs it with the
//!   Developer ID identity (its identifier is the bundle's,
//!   `dev.vitruvian.vrelay`). With no such identity the install fails, unless
//!   `--unsigned` says otherwise (then it is signed ad hoc).
//! - `~/.local/share/vrelay/vrelay`, a relative link to the executable inside
//!   the app (`Vitruvian Desktop Relay.app/Contents/MacOS/vrelay`). Its path never
//!   changes: it is what people type and what the agents' configs run. Up to
//!   0.1.5 it was the binary itself, a plain file; an install replaces either.
//! - `~/.local/share/vrelay/node_modules/`: the pinned desktop-commander and
//!   everything it imports, ripgrep's `rg` included (see [`layout`]).
//! - `~/.local/share/vrelay/bridge.json`: the absolute `node` (22.12 or
//!   newer) and desktop-commander's `dist/index.js`, read by
//!   `BridgeCommand::locate`.
//! - `~/Library/LaunchAgents/com.vitruvian.vrelay.plist`, from the template
//!   beside this crate. Its `PATH` starts with `node`'s folder, because
//!   launchd starts agents with a `PATH` that has no Homebrew or mise.
//! - `~/Library/LaunchAgents/com.vitruvian.vrelay.update.plist`, a second
//!   agent that runs `vrelay update` at load and every 6 hours
//!   ([`UPDATE_LABEL`]). Uninstall removes it too.
//! - `~/Library/Logs/vrelay/` (mode 0700), made before the agent is loaded:
//!   launchd does not make it, and the agent would never start.
//!
//! `--from <dir>` installs from an unpacked release (`vrelay-<v>/`) instead of
//! the Bazel runfiles. Its `vrelay` and its app must already carry a valid
//! Developer ID signature of the same team: they are checked, never
//! re-signed, and an unsigned one is refused ([`verify_prebuilt`],
//! [`verify_prebuilt_app`]), before anything is copied. The release's own
//! `vrelay` is not installed (it is there for updaters up to 0.1.5); the app
//! is. If loading the new copy fails, the old one is put back and started
//! again ([`finish`]).
//!
//! Every command it runs (`launchctl`, `codesign`, `security`, `plutil`,
//! `node`) comes in through [`Tools`] and [`Install::node`], so the tests run
//! the whole install against fakes in a temporary home.

pub mod bundle;
pub mod layout;
pub mod mcpb;
pub mod package;
pub mod payload;
pub mod publish;

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use vitruvian_relay_connector::bridge::{check_node, dc_home};
use vitruvian_relay_connector::config::Config;
use vitruvian_relay_connector::proc::output_within;
use vitruvian_relay_connector::rules;
use vitruvian_relay_connector::state::write_private;
use vitruvian_relay_connector::Result;

pub const LABEL: &str = "com.vitruvian.vrelay";
/// Set to `1` by `vrelay update` for the installer it runs.
pub const UPDATING_ENV: &str = vitruvian_relay_connector::update::ENV_UPDATING;
/// The agent that runs `vrelay update` (at load, then every 6 hours).
pub const UPDATE_LABEL: &str = "com.vitruvian.vrelay.update";
/// The code-signing identifier.
pub const IDENTIFIER: &str = "dev.vitruvian.vrelay";
/// Where the binary, the package and `bridge.json` go, relative to `HOME`.
pub const SHARE_REL: &str = ".local/share/vrelay";
/// The agent's log folder, relative to `HOME` (`vrelay`'s own default).
pub const LOG_REL: &str = "Library/Logs/vrelay";
pub const PLIST_REL_DIR: &str = "Library/LaunchAgents";

/// The inputs, relative to the runfiles folder.
pub const RUNFILES_VRELAY: &str = "_main/apps/suites/vitruvian-relay/connector/vrelay";
pub const RUNFILES_NODE_MODULES: &str =
    "_main/apps/suites/vitruvian-relay/connector/dc/node_modules";
pub const RUNFILES_PLIST: &str =
    "_main/apps/suites/vitruvian-relay/connector/scripts/com.vitruvian.vrelay.plist";
pub const RUNFILES_UPDATE_PLIST: &str =
    "_main/apps/suites/vitruvian-relay/connector/scripts/com.vitruvian.vrelay.update.plist";

/// Where an install puts things, for one home folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub share: PathBuf,
    /// `share/Vitruvian Desktop Relay.app`.
    pub app: PathBuf,
    /// The executable inside [`Paths::app`]: what the LaunchAgents run.
    pub app_bin: PathBuf,
    /// The stable path: a relative link to [`Paths::app_bin`].
    pub bin: PathBuf,
    pub node_modules: PathBuf,
    pub entry: PathBuf,
    pub bridge_json: PathBuf,
    pub log_dir: PathBuf,
    pub log: PathBuf,
    pub plist: PathBuf,
    /// The update agent's plist and its output.
    pub update_plist: PathBuf,
    pub update_log: PathBuf,
}

impl Paths {
    pub fn for_home(home: &Path) -> Paths {
        let share = home.join(SHARE_REL);
        let node_modules = share.join("node_modules");
        let log_dir = home.join(LOG_REL);
        let app = share.join(bundle::APP_NAME);
        Paths {
            app_bin: bundle::app_executable(&app),
            app,
            bin: share.join("vrelay"),
            entry: node_modules.join(layout::DC_PACKAGE).join(layout::DC_ENTRY),
            bridge_json: home.join(vitruvian_relay_connector::bridge::BRIDGE_JSON),
            log: log_dir.join("vrelay.log"),
            plist: home.join(PLIST_REL_DIR).join(format!("{LABEL}.plist")),
            update_plist: home
                .join(PLIST_REL_DIR)
                .join(format!("{UPDATE_LABEL}.plist")),
            update_log: log_dir.join("update-agent.log"),
            node_modules,
            share,
            log_dir,
        }
    }
}

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Fills the template in one pass: `__BIN__`, `__LOG__` and `__PATH__`
/// anywhere, and a line that is only `__ARGS__` becomes one `<string>` per
/// argument. A value is never searched again, so a path that itself holds
/// `__LOG__` stays as it is.
pub fn render_plist(
    template: &str,
    bin: &Path,
    args: &[&str],
    log: &Path,
    path_env: &str,
) -> String {
    let subs = [
        ("__BIN__", xml_escape(&bin.to_string_lossy())),
        ("__LOG__", xml_escape(&log.to_string_lossy())),
        ("__PATH__", xml_escape(path_env)),
    ];
    let mut out = String::with_capacity(template.len() + 256);
    for line in template.lines() {
        if line.trim() == "__ARGS__" {
            for a in args {
                out.push_str("\t\t<string>");
                out.push_str(&xml_escape(a));
                out.push_str("</string>\n");
            }
            continue;
        }
        let mut rest = line;
        while let Some(at) = rest.find("__") {
            out.push_str(&rest[..at]);
            let tail = &rest[at..];
            match subs.iter().find(|(ph, _)| tail.starts_with(ph)) {
                Some((ph, value)) => {
                    out.push_str(value);
                    rest = &tail[ph.len()..];
                }
                None => {
                    out.push_str("__");
                    rest = &tail[2..];
                }
            }
        }
        out.push_str(rest);
        out.push('\n');
    }
    out
}

/// The agent's `PATH`: `node`'s folder, then `/usr/bin:/bin`. A folder with
/// a `:` in it would split the list, so it is refused.
pub fn plist_path_env(node: &Path) -> Result<String> {
    const BASE: &str = "/usr/bin:/bin";
    match node.parent() {
        Some(d) if d.to_string_lossy().contains(':') => Err(format!(
            "{} has a ':' in its folder name, which would split the agent's PATH; \
             pass --node with a node in another folder",
            node.display()
        )),
        Some(d) if d != Path::new("/usr/bin") && d != Path::new("/bin") => {
            Ok(format!("{}:{BASE}", d.display()))
        }
        _ => Ok(BASE.to_string()),
    }
}

/// A code-signing identity from `security find-identity`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// The certificate's SHA-1, which `codesign -s` takes unambiguously.
    pub hash: String,
    pub name: String,
}

/// The first "Developer ID Application" identity in a
/// `security find-identity -v -p codesigning` listing (as
/// `developer_id_identity` in `apps/desktop/vitruvian-atrium/build.sh`).
/// Lines look like `  1) <40 hex> "Developer ID Application: Name (TEAM)"`.
pub fn developer_id_identity(listing: &str) -> Option<Identity> {
    listing.lines().find_map(|line| {
        let (_, rest) = line.split_once(") ")?;
        let (hash, quoted) = rest.trim_start().split_once(' ')?;
        let name = quoted.trim().strip_prefix('"')?.strip_suffix('"')?;
        let is_hash = hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit());
        (is_hash && name.starts_with("Developer ID Application:")).then(|| Identity {
            hash: hash.to_string(),
            name: name.to_string(),
        })
    })
}

/// The commands the install runs.
#[derive(Debug, Clone)]
pub struct Tools {
    pub launchctl: PathBuf,
    pub codesign: PathBuf,
    pub security: PathBuf,
    pub plutil: PathBuf,
}

impl Tools {
    pub fn system() -> Tools {
        Tools {
            launchctl: "/bin/launchctl".into(),
            codesign: "/usr/bin/codesign".into(),
            security: "/usr/bin/security".into(),
            plutil: "/usr/bin/plutil".into(),
        }
    }
}

/// What the install copies, found in the runfiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inputs {
    pub vrelay: PathBuf,
    /// A release's `Vitruvian Desktop Relay.app` (`--from`). `None` under Bazel, where
    /// the install assembles the app around [`Inputs::vrelay`].
    pub app: Option<PathBuf>,
    pub node_modules: PathBuf,
    pub plist_template: PathBuf,
    pub update_plist_template: PathBuf,
    /// The unpacked release folder, for `--from`: what the payload hashes are
    /// checked against ([`payload`]). `None` under Bazel.
    pub release_dir: Option<PathBuf>,
    /// The setup window to put in the app a checkout install assembles
    /// (`--setup-app`): the zip of `connector/setup`'s `macos_application`, or
    /// an unpacked `.app`. `None` unless named; a release's app has its own.
    pub setup_app: Option<PathBuf>,
}

impl Inputs {
    pub fn from_runfiles(dirs: &[PathBuf]) -> Result<Inputs> {
        dirs.iter()
            .map(|d| Inputs {
                vrelay: d.join(RUNFILES_VRELAY),
                app: None,
                node_modules: d.join(RUNFILES_NODE_MODULES),
                plist_template: d.join(RUNFILES_PLIST),
                update_plist_template: d.join(RUNFILES_UPDATE_PLIST),
                release_dir: None,
                setup_app: None,
            })
            .find(|i| {
                i.vrelay.is_file()
                    && i.node_modules.join(layout::DC_PACKAGE).is_dir()
                    && i.plist_template.is_file()
                    && i.update_plist_template.is_file()
            })
            .ok_or_else(|| {
                let looked: Vec<_> = dirs.iter().map(|d| d.display().to_string()).collect();
                format!(
                    "cannot find vrelay, desktop-commander and the plist template in the \
                     runfiles (looked in {}). Run it with: \
                     bazel run //apps/suites/vitruvian-relay/connector/scripts:install",
                    if looked.is_empty() {
                        "nothing".to_string()
                    } else {
                        looked.join(", ")
                    }
                )
            })
    }
}

impl Inputs {
    /// An unpacked release folder (`vrelay-<v>/`): what `package` lays out.
    pub fn from_release_dir(dir: &Path) -> Result<Inputs> {
        let app = dir.join(bundle::APP_NAME);
        let i = Inputs {
            vrelay: dir.join("vrelay"),
            app: Some(app.clone()),
            node_modules: dir.join("node_modules"),
            plist_template: dir.join("com.vitruvian.vrelay.plist"),
            update_plist_template: dir.join("com.vitruvian.vrelay.update.plist"),
            release_dir: Some(dir.to_path_buf()),
            setup_app: None,
        };
        for (what, path, is_dir) in [
            ("vrelay", &i.vrelay, false),
            ("node_modules", &i.node_modules, true),
            ("com.vitruvian.vrelay.plist", &i.plist_template, false),
            (
                "com.vitruvian.vrelay.update.plist",
                &i.update_plist_template,
                false,
            ),
            (bundle::APP_NAME, &app, true),
        ] {
            let ok = std::fs::symlink_metadata(path).is_ok_and(|m| {
                let t = m.file_type();
                !t.is_symlink() && if is_dir { t.is_dir() } else { t.is_file() }
            });
            if !ok {
                return Err(format!(
                    "{} has no {what} (or it is a link): --from takes an unpacked release \
                     folder, such as vrelay-<version>/",
                    dir.display()
                ));
            }
        }
        Ok(i)
    }
}

const STABLE_NODE_ADVICE: &str = "pass --node /absolute/path/to/node with a node that stays \
     put, such as Homebrew's (`brew install node`, then /opt/homebrew/bin/node) or mise's real \
     binary (the path `mise which node` prints)";

/// What `node` says `process.execPath` is: the real binary behind a launcher
/// or shim.
fn exec_path(node: &Path) -> Option<PathBuf> {
    let out = output_within(
        Command::new(node).args(["-p", "process.execPath"]),
        Duration::from_secs(10),
        4096,
    )
    .ok()??;
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && p.starts_with('/')).then(|| PathBuf::from(p))
}

/// Why `node` would not last, if it would not: it is (or, behind a launcher,
/// runs) a binary in a Bazel output tree (`bazel-out`), in a Bazel output
/// base ([`is_output_base`]), or inside the repo
/// checkout `workspace`. Those go with a `bazel clean`, a removed worktree
/// or a garbage-collected output base, and the agent would then fail every
/// start. This is the repo's own bazel_env `node`, which direnv puts first
/// on PATH.
pub fn unstable_node(node: &Path, workspace: Option<&Path>) -> Option<String> {
    let mut seen = vec![node.to_path_buf()];
    seen.extend(std::fs::canonicalize(node));
    if let Some(e) = exec_path(node) {
        seen.extend(std::fs::canonicalize(&e));
        seen.push(e);
    }
    let workspaces: Vec<PathBuf> = workspace
        .into_iter()
        .flat_map(|w| {
            [w.to_path_buf()]
                .into_iter()
                .chain(std::fs::canonicalize(w))
        })
        .collect();
    for p in &seen {
        if p.components().any(|c| c.as_os_str() == "bazel-out") {
            return Some(format!(
                "{} is {} in a Bazel output tree (bazel-out)",
                node.display(),
                via(node, p)
            ));
        }
        if let Some(w) = workspaces.iter().find(|w| p.starts_with(w)) {
            return Some(format!(
                "{} is {} inside the repo checkout {}",
                node.display(),
                via(node, p),
                w.display()
            ));
        }
        if let Some(base) = p.ancestors().skip(1).find(|a| is_output_base(a)) {
            return Some(format!(
                "{} is {} in Bazel's output base {}",
                node.display(),
                via(node, p),
                base.display()
            ));
        }
    }
    None
}

/// A Bazel output base: `execroot/`, `external/`, and the
/// `DO_NOT_BUILD_HERE` file Bazel writes in every one. All three, so a
/// person's own folder that happens to hold the two names is not mistaken
/// for one.
fn is_output_base(dir: &Path) -> bool {
    dir.join("execroot").is_dir()
        && dir.join("external").is_dir()
        && dir.join("DO_NOT_BUILD_HERE").is_file()
}

fn via(node: &Path, p: &Path) -> String {
    if p == node {
        "a node".to_string()
    } else {
        format!("{}, a node", p.display())
    }
}

/// The `node` to write into `bridge.json` and the plist: `explicit`
/// (`--node`) if given, else the first on `PATH` that is absolute, lasts
/// (see [`unstable_node`]) and is Node 22.12 or newer; the others are
/// passed over and named if none is left. Not resolved through symlinks:
/// Homebrew's `/opt/homebrew/bin/node` keeps working across `brew upgrade`.
pub fn resolve_node(
    explicit: Option<&Path>,
    path: Option<&str>,
    workspace: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(node) = explicit {
        if !node.is_absolute() {
            return Err(format!(
                "{} is not an absolute path: launchd starts vrelay from /, so pass \
                 --node /absolute/path/to/node",
                node.display()
            ));
        }
        if let Some(why) = unstable_node(node, workspace) {
            return Err(format!(
                "{why}, which can disappear and leave the agent unable to start. Instead, \
                 {STABLE_NODE_ADVICE}"
            ));
        }
        check_node(node)?;
        return Ok(node.to_path_buf());
    }
    let mut passed_over = Vec::new();
    for node in vitruvian_relay_connector::bridge::all_on_path("node", path) {
        if !node.is_absolute() {
            passed_over.push(format!("{} is not an absolute path", node.display()));
        } else if let Some(why) = unstable_node(&node, workspace) {
            passed_over.push(why);
        } else {
            match check_node(&node) {
                Ok(()) => return Ok(node),
                Err(e) => passed_over.push(e),
            }
        }
    }
    if passed_over.is_empty() {
        return Err(format!(
            "no `node` on PATH. desktop-commander needs Node.js 22.12 or newer: {STABLE_NODE_ADVICE}"
        ));
    }
    Err(format!(
        "no usable `node` on PATH:\n  {}\ndesktop-commander needs Node.js 22.12 or newer \
         that stays put: {STABLE_NODE_ADVICE}",
        passed_over.join("\n  ")
    ))
}

/// Waits the install allows itself.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// How long a booted-out agent may take to go. `None` (what an install
    /// uses): launchd's own limit for the agent, from the `ExitTimeOut` in its
    /// installed plist (launchd's default, 20 s, if it has none) plus
    /// [`Timing::exit_margin`]; launchd kills the agent when that runs out.
    /// `Some` is for tests.
    pub bootout_wait: Option<Duration>,
    /// Added to launchd's exit timeout, for launchd's own bookkeeping.
    pub exit_margin: Duration,
    /// How long an install or uninstall waits for a running `vrelay update` (or
    /// another install) to finish before it gives up.
    pub lock_wait: Duration,
    /// Between signing attempts: this, then twice this (atrium's backoff).
    pub sign_backoff: Duration,
    /// How long `vrelay agents install` / `uninstall` may take. Past it the
    /// install carries on without it.
    pub agents_wait: Duration,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing {
            bootout_wait: None,
            exit_margin: Duration::from_secs(5),
            lock_wait: Duration::from_secs(120),
            sign_backoff: Duration::from_secs(1),
            agents_wait: Duration::from_secs(240),
        }
    }
}

impl Timing {
    /// How long to wait for the agent whose installed plist reads `plist` to
    /// stop.
    pub fn bootout(&self, plist: Option<&str>) -> Duration {
        self.bootout_wait.unwrap_or_else(|| {
            let t = plist
                .and_then(exit_timeout_secs)
                .unwrap_or(LAUNCHD_EXIT_TIMEOUT_SECS);
            Duration::from_secs(t) + self.exit_margin
        })
    }
}

/// launchd's `ExitTimeOut` when a plist has none: it sends SIGKILL after this
/// many seconds of a stopping agent.
pub const LAUNCHD_EXIT_TIMEOUT_SECS: u64 = 20;

/// The `ExitTimeOut` a plist sets, in seconds.
pub fn exit_timeout_secs(plist: &str) -> Option<u64> {
    let after = plist.split("<key>ExitTimeOut</key>").nth(1)?;
    let start = after.find("<integer>")? + "<integer>".len();
    let end = after[start..].find("</integer>")? + start;
    // Nothing else may sit between the key and its value.
    if !after[..start - "<integer>".len()].trim().is_empty() {
        return None;
    }
    after[start..end].trim().parse().ok()
}

pub struct Install {
    pub home: PathBuf,
    /// vrelay's state folder (`VRELAY_HOME`, else under `~/Library`): where the
    /// lock that `vrelay update` holds is.
    pub state_dir: PathBuf,
    pub uid: u32,
    pub inputs: Inputs,
    pub tools: Tools,
    pub node: PathBuf,
    /// `--unsigned`: install without signing, with a warning.
    pub unsigned: bool,
    /// `--from <dir>`: the binaries are a release's, already signed with a
    /// Developer ID. They are checked and never re-signed; an unsigned one is
    /// refused.
    pub from_release: bool,
    /// The hashes this installer was sealed with ([`payload::baked`]); a
    /// `--from` install needs them and refuses without.
    pub payload: Option<payload::Expected>,
    /// Run by `vrelay update` (`VRELAY_UPDATING`), whose own agent must not be
    /// stopped: it is this process's parent.
    pub updating: bool,
    /// The repo checkout (`BUILD_WORKSPACE_DIRECTORY`): no `node` from in it.
    pub workspace: Option<PathBuf>,
    pub timing: Timing,
}

/// How long the search check (`node` finding and running `rg`) may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
/// How many times codesign is tried (the timestamp server can flake).
const SIGN_ATTEMPTS: u32 = 3;

/// The installer's search check (see the file).
pub const SEARCH_PROBE: &str = include_str!("search_probe.mjs");

const UNTOUCHED: &str = "Nothing was changed: a running vrelay keeps running.";
const NOT_REPLACED: &str = "Nothing was replaced, and the old vrelay may still be running. \
                            Run the install again.";
const STOPPED: &str = "vrelay is stopped now: fix this, then run the install again \
                       (bazel run //apps/suites/vitruvian-relay/connector/scripts:install).";

/// Everything checked and staged before the running agent is stopped.
struct Prepared {
    identity: Option<Identity>,
    /// Who signed a release's binary (`--from`).
    signed_by: Option<String>,
    platform: String,
    /// The new app, `Vitruvian Desktop Relay.app.new`.
    app: PathBuf,
    /// Where a checkout install assembles and signs the app under its own
    /// name before it becomes [`Prepared::app`]; gone once staging is done.
    app_build: PathBuf,
    node_modules: PathBuf,
    plist: PathBuf,
    update_plist: PathBuf,
}

impl Prepared {
    fn discard(&self) {
        for p in self.staged() {
            let _ = remove_path(p);
        }
    }

    fn staged(&self) -> [&PathBuf; 5] {
        [
            &self.app,
            &self.app_build,
            &self.node_modules,
            &self.plist,
            &self.update_plist,
        ]
    }
}

/// Holds the lock `vrelay update` holds, so an install, an uninstall and an
/// update never run at once (they share the `.new` and `.old` copies and
/// the agents' state). Waits up to `wait` for the other to finish.
fn take_lock(
    state_dir: &Path,
    wait: Duration,
) -> Result<vitruvian_relay_connector::update::UpdateLock> {
    vitruvian_relay_connector::update::lock_waiting(state_dir, wait).map_err(|e| {
        format!(
            "{e}\nNothing was changed. Wait for it to finish (`vrelay update` takes a minute or \
             two; its log is update.log) and run this again."
        )
    })
}

pub fn install(i: &Install, out: &mut dyn Write) -> Result<()> {
    // The update that runs this installer (`updating`) already holds the lock,
    // and is this process's parent.
    let _lock = if i.updating {
        None
    } else {
        Some(take_lock(&i.state_dir, i.timing.lock_wait)?)
    };
    let p = Paths::for_home(&i.home);
    // launchd's own limit for the running agent, from the plist it was loaded
    // with: the exit timeout it will be given.
    let wait = i
        .timing
        .bootout(std::fs::read_to_string(&p.plist).ok().as_deref());
    // Copies an earlier install left aside go now, while the running agent
    // still runs: [`finish`] needs those names free once it has stopped it.
    Old::of(&p)
        .clear()
        .map_err(|e| format!("{e}\n{UNTOUCHED}"))?;
    let prep = prepare(i, &p, out).map_err(|e| format!("{e}\n{UNTOUCHED}"))?;
    if let Err(e) = bootout(&i.tools, i.uid, wait) {
        prep.discard();
        return Err(format!("{e}\n{NOT_REPLACED}"));
    }
    finish(i, &p, &prep, wait, out)?;
    // It passed in staging, and a rename keeps pnpm's relative links, so
    // this should not fail; if it does, the agent is already running.
    let rg = layout::find_rg(&p.node_modules, &prep.platform).map_err(|e| {
        // The connector is running; the update agent still goes in.
        let _ = install_update_agent(i, &p, &prep);
        format!(
            "{e}\nvrelay is installed and running, but desktop-commander's search will not \
             work until this is fixed. To check: `{} tools` lists the tools, and a search \
             from Claude shows the error; run the install again to fix it (it checks search \
             before it stops the agent).",
            p.bin.display()
        )
    })?;

    say(
        out,
        &format!("Installed vrelay as the LaunchAgent {LABEL}."),
    );
    let signed = match (&prep.identity, &prep.signed_by) {
        (Some(id), _) => format!("signed by {}", id.name),
        (None, Some(who)) => format!("signed by {who}"),
        (None, None) => "unsigned".to_string(),
    };
    say(out, &format!("  App:     {} ({signed})", p.app.display()));
    say(
        out,
        &format!("  Binary:  {} (a link to the app's)", p.bin.display()),
    );
    say(out, &format!("  Node:    {}", i.node.display()));
    say(out, &format!("  Search:  {}", rg.display()));
    say(out, &format!("  Log:     {}", p.log.display()));
    say(out, &format!("  Plist:   {}", p.plist.display()));
    // The update agent is loaded last, after the plugins: it runs `vrelay update`
    // at load, and an update must not start while this install is still
    // setting things up. (It also takes the lock this install holds.) Its
    // failure is reported, not an install failure.
    agents(i, &p, "install", out);
    match install_update_agent(i, &p, &prep) {
        Ok(()) => say(
            out,
            &format!(
                "  Updates: checks for a new release every 6 hours (log: {}). \
                 To turn that off: `{} update --disable`",
                vitruvian_relay_connector::update::log_path(&p.log_dir).display(),
                p.bin.display()
            ),
        ),
        Err(e) => say(
            out,
            &format!(
                "warning: vrelay is installed, but its update agent is not loaded, so it will \
                 not update itself: {e}. Run the install again to retry."
            ),
        ),
    }
    say(
        out,
        &format!(
            "It waits for a sign-in until you run `{} login`. To remove it: {}",
            p.bin.display(),
            if i.from_release {
                "run `install --uninstall` from the release folder"
            } else {
                "bazel run //apps/suites/vitruvian-relay/connector/scripts:uninstall"
            }
        ),
    );
    let state = Config::from_lookup(|k| (k == "HOME").then(|| i.home.to_string_lossy().into()));
    say(
        out,
        &format!(
            "To stop remote calls at once: `{bin} pause` (no tools visible, every call \
             refused); `{bin} resume` undoes it. After editing {rules}, run `{bin} reload`: \
             the running agent keeps the rules it loaded until then. `{bin} status` shows \
             which are in use.",
            bin = p.bin.display(),
            rules = rules::rules_path(&state.dir).display(),
        ),
    );
    for w in rules::file_warnings(&state.dir) {
        say(out, &format!("warning: {w}"));
    }
    // A new install's next step. An update has nobody at a terminal, and
    // the permissions it had carry over.
    if !i.updating {
        say(
            out,
            "Next: run ~/.local/share/vrelay/vrelay permissions to set up macOS permissions.",
        );
    }
    Ok(())
}

fn utf8(p: &Path) -> Result<&str> {
    p.to_str().ok_or_else(|| {
        format!(
            "{} is not UTF-8, which a LaunchAgent plist cannot name",
            p.display()
        )
    })
}

/// Every check that can fail, and the new copy staged beside the old one
/// (`Vitruvian Desktop Relay.app.new`, `node_modules.new`, `com.vitruvian.vrelay.plist.new`):
/// signed, its search working, its plist linted. Nothing running is touched.
fn prepare(i: &Install, p: &Paths, out: &mut dyn Write) -> Result<Prepared> {
    // First, before anything is read from the release or copied: its
    // node_modules (and plugin) are exactly what this signed installer was
    // sealed with.
    if i.from_release {
        let dir = i
            .inputs
            .release_dir
            .as_deref()
            .ok_or("--from needs an unpacked release folder")?;
        let expected = i.payload.as_ref().ok_or(payload::NOT_SEALED)?;
        payload::verify(dir, expected)?;
    }
    let platform = layout::rg_platform()
        .ok_or("@vscode/ripgrep has no rg for this platform, so search would not work")?;
    if !i.node.is_absolute() {
        return Err(format!("{} is not an absolute path", i.node.display()));
    }
    if let Some(why) = unstable_node(&i.node, i.workspace.as_deref()) {
        return Err(format!("{why}. Instead, {STABLE_NODE_ADVICE}"));
    }
    check_node(&i.node)?;
    for path in [&i.node, &p.bin, &p.app_bin, &p.entry, &p.log, &p.plist] {
        utf8(path)?;
    }
    let path_env = plist_path_env(&i.node)?;
    if i.from_release && i.unsigned {
        return Err(
            "--from and --unsigned cannot go together: a release is installed only \
                    with the Developer ID signature it was built with"
                .into(),
        );
    }
    let read = |path: &Path| {
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))
    };
    // A release's plists are the ones compiled into this installer: the loose
    // copies in the folder must be identical and are never what is used.
    let template = |path: &Path, embedded: &str| -> Result<String> {
        let text = read(path)?;
        if !i.from_release {
            return Ok(text);
        }
        if text != embedded {
            return Err(format!(
                "{} is not the plist compiled into this installer, so the release is not \
                 installed",
                path.display()
            ));
        }
        Ok(embedded.to_string())
    };
    // The agents run the app's executable, so macOS sees the app.
    let plist_text = render_plist(
        &template(&i.inputs.plist_template, payload::EMBEDDED_PLIST)?,
        &p.app_bin,
        &["run"],
        &p.log,
        &path_env,
    );
    let update_plist_text = render_plist(
        &template(
            &i.inputs.update_plist_template,
            payload::EMBEDDED_UPDATE_PLIST,
        )?,
        &p.app_bin,
        &["update"],
        &p.update_log,
        &path_env,
    );
    let identity = if i.from_release {
        None
    } else if i.unsigned {
        say(
            out,
            "warning: installing unsigned (--unsigned; the app is signed ad hoc). macOS ties \
             what you allow vrelay to do to its signature, so you may be asked again after \
             every reinstall.",
        );
        None
    } else {
        Some(find_identity(&i.tools)?)
    };
    // A release's vrelay and app are checked where they are, before anything
    // is copied: the app must be signed by the team that signed vrelay.
    let signed_by = if i.from_release {
        let app = i
            .inputs
            .app
            .as_deref()
            .ok_or("--from needs the release's Vitruvian Desktop Relay.app")?;
        let (who, team) = verify_prebuilt_signer(&i.tools, &i.inputs.vrelay)?;
        verify_prebuilt_app(&i.tools, app, &team)?;
        Some(who)
    } else {
        None
    };

    std::fs::create_dir_all(&p.share).map_err(|e| format!("create {}: {e}", p.share.display()))?;
    let prep = Prepared {
        identity,
        signed_by,
        platform,
        app: p.share.join(format!("{}.new", bundle::APP_NAME)),
        app_build: p.share.join(format!("{}.build", bundle::APP_NAME)),
        node_modules: p.share.join("node_modules.new"),
        plist: p.share.join(format!("{LABEL}.plist.new")),
        update_plist: p.share.join(format!("{UPDATE_LABEL}.plist.new")),
    };
    // Left over from an install that was cut short (`vrelay.new` from one
    // before the app).
    remove_path(&p.share.join("vrelay.new"))?;
    for s in prep.staged() {
        remove_path(s)?;
    }
    if let Err(e) = stage(i, &prep, &plist_text, &update_plist_text, &p.log_dir) {
        prep.discard();
        return Err(e);
    }
    Ok(prep)
}

/// What a release's binary must be: validly signed (`codesign --verify
/// --strict`), by a Developer ID Application certificate, with a Team ID.
/// Returns who signed it. Never signs anything.
pub fn verify_prebuilt(tools: &Tools, bin: &Path) -> Result<String> {
    verify_prebuilt_signer(tools, bin).map(|(who, _)| who)
}

/// [`verify_prebuilt`], and the Team ID that signed it.
fn verify_prebuilt_signer(tools: &Tools, bin: &Path) -> Result<(String, String)> {
    use vitruvian_relay_connector::update::parse_signing_info;
    let verify = run(Command::new(&tools.codesign)
        .args(["--verify", "--strict"])
        .arg(bin))?;
    if !verify.status.success() {
        return Err(format!(
            "{} does not carry a valid code signature ({}). With --from, vrelay installs only a \
             binary that is already signed with a Developer ID, and does not sign one itself: \
             use the release's tarball, or install from a checkout with \
             `bazel run //apps/suites/vitruvian-relay/connector/scripts:install`",
            bin.display(),
            String::from_utf8_lossy(&verify.stderr).trim()
        ));
    }
    let details = run(Command::new(&tools.codesign).arg("-dvv").arg(bin))?;
    let info = parse_signing_info(&String::from_utf8_lossy(&details.stderr));
    match (info.developer_id(), info.team_id, info.authority) {
        (true, Some(team), Some(who)) => {
            // What `vrelay update` holds a release to: Apple's chain, that team
            // in the certificate, and the Developer ID Application extensions.
            // A name that merely starts "Developer ID Application:", from a
            // certificate Apple did not issue, does not satisfy it.
            let requirement = vitruvian_relay_connector::update::developer_id_requirement(&team)?;
            let strict = run(Command::new(&tools.codesign)
                .args(["--verify", "--strict"])
                .arg(format!("-R={requirement}"))
                .arg(bin))?;
            if !strict.status.success() {
                return Err(format!(
                    "{} is signed as {who}, but the signature is not a Developer ID Application \
                     one of team {team} issued by Apple ({}), so --from will not install it",
                    bin.display(),
                    String::from_utf8_lossy(&strict.stderr).trim()
                ));
            }
            Ok((format!("{who} [{team}]"), team))
        }
        (_, _, who) => Err(format!(
            "{} is signed, but not with a Developer ID Application certificate and a Team ID \
             ({}), so it is not a release build and --from will not install it",
            bin.display(),
            who.unwrap_or_else(|| "ad hoc".to_string())
        )),
    }
}

/// What a release's app must be: signed so that it satisfies the same
/// Developer ID requirement as its `vrelay`, for the same `team`. Never signs
/// anything.
pub fn verify_prebuilt_app(tools: &Tools, app: &Path, team: &str) -> Result<()> {
    let requirement = vitruvian_relay_connector::update::developer_id_requirement(team)?;
    let verify = run(Command::new(&tools.codesign)
        .args(["--verify", "--strict"])
        .arg(format!("-R={requirement}"))
        .arg(app))?;
    if !verify.status.success() {
        return Err(format!(
            "{} is not signed with a Developer ID Application certificate of team {team}, the \
             team that signed its vrelay ({}), so --from will not install it",
            app.display(),
            String::from_utf8_lossy(&verify.stderr).trim()
        ));
    }
    // The setup window inside it, when there is one, is held to the same
    // requirement: the app's seal covers it, but it is what runs on its own.
    let setup = bundle::setup_app_path(app);
    if std::fs::symlink_metadata(&setup).is_ok() {
        let verify = run(Command::new(&tools.codesign)
            .args(["--verify", "--strict"])
            .arg(format!("-R={requirement}"))
            .arg(&setup))?;
        if !verify.status.success() {
            return Err(format!(
                "{} is not signed with a Developer ID Application certificate of team {team}, \
                 the team that signed its vrelay ({}), so --from will not install it",
                setup.display(),
                String::from_utf8_lossy(&verify.stderr).trim()
            ));
        }
    }
    Ok(())
}

/// The new app at [`Prepared::app`]. A checkout install assembles it around
/// the runfiles' `vrelay` (with the setup window in `Contents/Helpers/` when
/// `--setup-app` named one) and signs it, the setup window first, since the
/// app's signature seals it (ad hoc under `--unsigned`); `--from`
/// copies the release's, already checked, and holds the copy to the hash this
/// installer was sealed with, so what is installed is what was checked.
fn stage_app(i: &Install, prep: &Prepared) -> Result<()> {
    if i.from_release {
        let src = i.inputs.app.as_deref().ok_or("--from needs the app")?;
        layout::copy_tree_standalone(src, &prep.app)?;
        let expected = i.payload.as_ref().ok_or(payload::NOT_SEALED)?;
        if payload::tree_hash(&prep.app)? != expected.app {
            return Err(format!(
                "the copy of {} is not what this installer was built with",
                src.display()
            ));
        }
        return Ok(());
    }
    std::fs::create_dir(&prep.app_build)
        .map_err(|e| format!("create {}: {e}", prep.app_build.display()))?;
    let built = bundle::assemble_app(
        &prep.app_build,
        &i.inputs.vrelay,
        vitruvian_relay_connector::version::VERSION,
    )?;
    if let Some(setup) = &i.inputs.setup_app {
        let nested = bundle::place_setup_app(&built, setup)?;
        match &prep.identity {
            Some(id) => sign_path(
                &i.tools,
                id,
                &nested,
                Some(bundle::SETUP_BUNDLE_ID),
                Entitlements::None,
                i.timing.sign_backoff,
            )?,
            None => package::resign_ad_hoc(&i.tools, &nested)?,
        }
    }
    // Signed under its own name, then moved: the signature covers what is
    // inside the bundle, not its folder's name.
    match &prep.identity {
        Some(id) => sign_path(
            &i.tools,
            id,
            &built,
            None,
            Entitlements::Vrelay,
            i.timing.sign_backoff,
        )?,
        None => package::resign_ad_hoc(&i.tools, &built)?,
    }
    std::fs::rename(&built, &prep.app)
        .map_err(|e| format!("move {} to {}: {e}", built.display(), prep.app.display()))?;
    remove_path(&prep.app_build)
}

fn stage(
    i: &Install,
    prep: &Prepared,
    plist_text: &str,
    update_plist_text: &str,
    log_dir: &Path,
) -> Result<()> {
    stage_app(i, prep)?;
    if i.from_release {
        layout::copy_tree_standalone(&i.inputs.node_modules, &prep.node_modules)?;
    } else {
        layout::copy_tree(&i.inputs.node_modules, &prep.node_modules)?;
    }
    layout::find_rg(&prep.node_modules, &prep.platform)
        .map_err(|e| format!("desktop-commander's search would not work: {e}"))?;
    probe_search(&i.node, &prep.node_modules)?;
    for (path, text) in [
        (&prep.plist, plist_text),
        (&prep.update_plist, update_plist_text),
    ] {
        std::fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
        let lint = run(Command::new(&i.tools.plutil).arg("-lint").arg(path))?;
        if !lint.status.success() {
            return Err(format!(
                "plutil -lint rejects the plist: {}",
                String::from_utf8_lossy(&lint.stdout).trim()
            ));
        }
    }
    // Harmless for a running agent, and launchd will not make it.
    make_log_dir(log_dir)
}

/// The installed `node` finds `rg` from desktop-commander's real entry
/// point and runs it ([`SEARCH_PROBE`]). Returns where it found it.
pub fn probe_search(node: &Path, node_modules: &Path) -> Result<PathBuf> {
    let entry = node_modules.join(layout::DC_PACKAGE).join(layout::DC_ENTRY);
    let entry =
        std::fs::canonicalize(&entry).map_err(|e| format!("no {}: {e}", entry.display()))?;
    let probe = output_within(
        Command::new(node)
            .args(["--input-type=module", "-e", SEARCH_PROBE])
            .arg(&entry),
        PROBE_TIMEOUT,
        1 << 16,
    )
    .map_err(|e| format!("cannot run {}: {e}", node.display()))?
    .ok_or_else(|| {
        format!(
            "the search check did not finish in {} s",
            PROBE_TIMEOUT.as_secs()
        )
    })?;
    if !probe.status.success() {
        return Err(format!(
            "desktop-commander's search would not work: node could not find or run \
             ripgrep from the installed package: {}",
            String::from_utf8_lossy(&probe.stderr).trim()
        ));
    }
    Ok(PathBuf::from(
        String::from_utf8_lossy(&probe.stdout).trim().to_string(),
    ))
}

/// Where the previous install's app, `vrelay` and `node_modules` wait while
/// the new ones go in ([`finish`]), and come back from ([`roll_back`]).
struct Old {
    app: PathBuf,
    bin: PathBuf,
    node_modules: PathBuf,
}

impl Old {
    fn of(p: &Paths) -> Old {
        Old {
            app: p.share.join(format!("{}.old", bundle::APP_NAME)),
            bin: p.share.join("vrelay.old"),
            node_modules: p.share.join("node_modules.old"),
        }
    }

    fn remove(&self) -> Result<()> {
        for o in [&self.app, &self.bin, &self.node_modules] {
            remove_path(o)?;
        }
        Ok(())
    }

    /// Removes what an earlier install left, before the agent is stopped.
    /// Says which copy would not go, and how to get past it.
    fn clear(&self) -> Result<()> {
        // An injected failure reads as a real one: it names the path.
        fail_point("clear-old")
            .map_err(|e| format!("remove {}: {e}", self.app.display()))
            .and_then(|()| self.remove())
            .map_err(|e| {
                format!(
                    "a copy an earlier install left behind could not be removed: {e}. Remove \
                     it (or make it writable) and run the install again."
                )
            })
    }
}

/// What `Paths::bin` links to: the app's executable, relative to the folder
/// both are in, so the link survives the folder being moved.
pub fn bin_link_target() -> PathBuf {
    bundle::app_executable(Path::new(bundle::APP_NAME))
}

/// After the old agent is stopped: move the old app and `vrelay` (a plain
/// file up to 0.1.5, a link since) aside, the new app in, link `vrelay` to it,
/// then the package, `bridge.json` and the plist, and load the agent. If any
/// of that fails and there was an install before, it is put back and started
/// again: an update must never leave the Mac with no working connector. Once
/// the new one is running, failing to remove the old copies is only a warning
/// in `out`.
fn finish(
    i: &Install,
    p: &Paths,
    prep: &Prepared,
    wait: Duration,
    out: &mut dyn Write,
) -> Result<()> {
    // `install` cleared the `.old` names before the agent was stopped
    // ([`Old::clear`]), and the lock keeps them clear.
    let old = Old::of(p);
    let exists = |path: &Path| std::fs::symlink_metadata(path).is_ok();
    let before = Before {
        bridge: std::fs::read(&p.bridge_json).ok(),
        plist: std::fs::read(&p.plist).ok(),
        had_app: exists(&p.app),
        had_bin: exists(&p.bin),
        had_nm: exists(&p.node_modules),
    };
    let had_nm = before.had_nm;
    let placed = (|| -> Result<()> {
        for (now, aside, had) in [
            (&p.app, &old.app, before.had_app),
            (&p.bin, &old.bin, before.had_bin),
        ] {
            if had {
                std::fs::rename(now, aside)
                    .map_err(|e| format!("move the old {} aside: {e}", now.display()))?;
            }
        }
        std::fs::rename(&prep.app, &p.app)
            .map_err(|e| format!("move {} into place: {e}", p.app.display()))?;
        fail_point("link")?;
        std::os::unix::fs::symlink(bin_link_target(), &p.bin)
            .map_err(|e| format!("link {} to the app: {e}", p.bin.display()))?;
        if had_nm {
            std::fs::rename(&p.node_modules, &old.node_modules)
                .map_err(|e| format!("move the old {} aside: {e}", p.node_modules.display()))?;
        }
        std::fs::rename(&prep.node_modules, &p.node_modules)
            .map_err(|e| format!("move {} into place: {e}", p.node_modules.display()))?;
        let bridge = serde_json::json!({"node": utf8(&i.node)?, "entry": utf8(&p.entry)?});
        write_private(&p.bridge_json, format!("{bridge:#}\n").as_bytes())?;
        fail_point("bridge")?;
        let plist_dir = p.plist.parent().expect("the plist has a folder");
        std::fs::create_dir_all(plist_dir)
            .map_err(|e| format!("create {}: {e}", plist_dir.display()))?;
        std::fs::rename(&prep.plist, &p.plist)
            .map_err(|e| format!("move {} into place: {e}", p.plist.display()))?;
        load(&i.tools, i.uid, LABEL, &p.plist, &p.log)
    })();
    match placed {
        // The new version is running: a leftover `.old` is not worth a roll
        // back (that would stop a working agent). The next install removes it.
        Ok(()) => {
            if let Err(e) = fail_point("clean").and_then(|()| old.remove()) {
                say(
                    out,
                    &format!(
                        "warning: could not remove the previous version's copy ({e}). The new \
                         version is installed and running; the next install removes it."
                    ),
                );
            }
            Ok(())
        }
        Err(e) => Err(roll_back(i, p, prep, &before, e, wait)),
    }
}

// Test-only: the step at which [`finish`] fails, for the steps no fake
// command can break (creating the link; just after writing `bridge.json`,
// whose temp file has a random name; removing the `.old` copies, before the
// agent is stopped and after the new one runs). Per thread, so parallel tests do not see each other's.
#[cfg(test)]
thread_local! {
    static FAIL_AT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Fails when a test asked [`finish`] to fail at `step`; nothing in a real
/// build, where the check is compiled out.
fn fail_point(step: &'static str) -> Result<()> {
    #[cfg(test)]
    if FAIL_AT.with(|f| f.get()) == Some(step) {
        return Err(format!("injected failure at {step}"));
    }
    let _ = step;
    Ok(())
}

/// What was installed before this one, for [`roll_back`].
struct Before {
    bridge: Option<Vec<u8>>,
    plist: Option<Vec<u8>>,
    had_app: bool,
    had_bin: bool,
    had_nm: bool,
}

/// Puts the previous install back and starts it, and says what happened.
/// With no previous install there is nothing to put back.
/// The app and `vrelay` come back exactly as they were: a plain `vrelay`
/// with no app (up to 0.1.5), or the older app and its link.
fn roll_back(
    i: &Install,
    p: &Paths,
    prep: &Prepared,
    before: &Before,
    err: String,
    wait: Duration,
) -> String {
    let old = Old::of(p);
    // Whatever half-loaded, stop it before its files move.
    let _ = bootout_label(&i.tools, i.uid, LABEL, wait);
    let restore = || -> Result<()> {
        for (now, old, had) in [
            (&p.app, &old.app, before.had_app),
            (&p.bin, &old.bin, before.had_bin),
            (&p.node_modules, &old.node_modules, before.had_nm),
        ] {
            if !had {
                remove_path(now)?;
            } else if std::fs::symlink_metadata(old).is_ok() {
                remove_path(now)?;
                std::fs::rename(old, now)
                    .map_err(|e| format!("put {} back: {e}", now.display()))?;
            }
        }
        match &before.bridge {
            Some(b) => write_private(&p.bridge_json, b)?,
            None => remove_path(&p.bridge_json)?,
        }
        match &before.plist {
            Some(text) => std::fs::write(&p.plist, text)
                .map_err(|e| format!("put {} back: {e}", p.plist.display()))?,
            None => remove_path(&p.plist)?,
        }
        Ok(())
    };
    let restored = restore();
    // Whatever of the new copy did not get moved in.
    prep.discard();
    // Not the app: a 0.1.5 install had none, and its plain vrelay ran on its own.
    if !(before.had_bin && before.had_nm) {
        return format!("{err}\n{STOPPED}");
    }
    match restored.and_then(|()| load(&i.tools, i.uid, LABEL, &p.plist, &p.log)) {
        Ok(()) => format!(
            "{err}\nThe previous vrelay is back and running again; the new one was not installed."
        ),
        Err(e2) => {
            format!("{err}\nPutting the previous vrelay back also failed ({e2}).\n{STOPPED}")
        }
    }
}

/// `launchctl enable`, `bootstrap` and a check that the agent stayed loaded.
/// Enable first: bootstrap refuses a service someone once disabled.
fn load(tools: &Tools, uid: u32, label: &str, plist: &Path, log: &Path) -> Result<()> {
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/{label}");
    let enable = run(Command::new(&tools.launchctl).args(["enable", &service]))?;
    if !enable.status.success() {
        return Err(format!(
            "launchctl enable {service} failed: {}",
            String::from_utf8_lossy(&enable.stderr).trim()
        ));
    }
    let boot = run(Command::new(&tools.launchctl)
        .args(["bootstrap", &domain])
        .arg(plist))?;
    if !boot.status.success() {
        return Err(format!(
            "launchctl bootstrap {domain} {} failed: {}",
            plist.display(),
            String::from_utf8_lossy(&boot.stderr).trim()
        ));
    }
    if !loaded(tools, &service) {
        return Err(format!(
            "{label} did not stay loaded; see {}",
            log.display()
        ));
    }
    Ok(())
}

/// The update agent: its plist is put in place, and it is loaded unless it
/// already is, with this very plist. A loaded one is only stopped and loaded
/// again when its plist changed, and never by `vrelay update` itself (its
/// own agent is its parent: stopping it would end the update half way).
fn install_update_agent(i: &Install, p: &Paths, prep: &Prepared) -> Result<()> {
    let new = std::fs::read(&prep.update_plist)
        .map_err(|e| format!("read {}: {e}", prep.update_plist.display()))?;
    let old = std::fs::read(&p.update_plist).ok();
    std::fs::rename(&prep.update_plist, &p.update_plist)
        .map_err(|e| format!("move {} into place: {e}", p.update_plist.display()))?;
    let service = format!("gui/{}/{UPDATE_LABEL}", i.uid);
    if loaded(&i.tools, &service) {
        if old.as_deref() == Some(new.as_slice()) || i.updating {
            return Ok(());
        }
        bootout_label(&i.tools, i.uid, UPDATE_LABEL, i.timing.bootout(None))?;
    }
    load(
        &i.tools,
        i.uid,
        UPDATE_LABEL,
        &p.update_plist,
        &p.update_log,
    )
}

pub(crate) fn find_identity(tools: &Tools) -> Result<Identity> {
    let listing =
        run(Command::new(&tools.security).args(["find-identity", "-v", "-p", "codesigning"]))?;
    developer_id_identity(&String::from_utf8_lossy(&listing.stdout)).ok_or_else(|| {
        "no Developer ID Application identity to sign vrelay with \
         (`security find-identity -v -p codesigning` lists none). To get one: in Xcode, \
         Settings > Accounts > your team > Manage Certificates > + > Developer ID \
         Application (needs Apple Developer Program membership), which puts it in your \
         login keychain. Or install without signing: \
         bazel run //apps/suites/vitruvian-relay/connector/scripts:install -- --unsigned"
            .to_string()
    })
}

/// Whether a signature carries [`bundle::ENTITLEMENTS`]. Everything that
/// runs vrelay (the app, the top-level `vrelay`) does; the `install` helper
/// never triggers a prompt, so it does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entitlements {
    None,
    Vrelay,
}

/// Signs as the Mac apps are signed (`codesign_with_timestamp_retry` in
/// apps/desktop/vitruvian-atrium/build.sh: `--strip-disallowed-xattrs`,
/// hardened runtime, secure timestamp, 3 tries with a growing wait), then
/// verifies.
pub(crate) fn sign(
    tools: &Tools,
    id: &Identity,
    bin: &Path,
    identifier: &str,
    entitlements: Entitlements,
    backoff: Duration,
) -> Result<()> {
    sign_path(tools, id, bin, Some(identifier), entitlements, backoff)
}

/// [`sign`], for a binary or a bundle. `identifier: None` leaves the
/// signing identifier to codesign, which for a bundle is its
/// `CFBundleIdentifier`.
pub(crate) fn sign_path(
    tools: &Tools,
    id: &Identity,
    bin: &Path,
    identifier: Option<&str>,
    entitlements: Entitlements,
    backoff: Duration,
) -> Result<()> {
    // Written once for all the tries, and removed when this returns.
    let file = match entitlements {
        Entitlements::Vrelay => Some(bundle::EntitlementsFile::write()?),
        Entitlements::None => None,
    };
    let mut last = String::new();
    for attempt in 1..=SIGN_ATTEMPTS {
        let mut cmd = Command::new(&tools.codesign);
        cmd.args(["--force", "--strip-disallowed-xattrs"]).args([
            "--options",
            "runtime",
            "--timestamp",
        ]);
        if let Some(f) = &file {
            cmd.arg("--entitlements").arg(&f.path);
        }
        if let Some(identifier) = identifier {
            cmd.args(["--identifier", identifier]);
        }
        let signed = run(cmd.args(["--sign", &id.hash]).arg(bin))?;
        if signed.status.success() {
            let verify = run(Command::new(&tools.codesign)
                .args(["--verify", "--strict"])
                .arg(bin))?;
            if !verify.status.success() {
                return Err(format!(
                    "codesign --verify rejects {}: {}",
                    bin.display(),
                    String::from_utf8_lossy(&verify.stderr).trim()
                ));
            }
            return Ok(());
        }
        last = String::from_utf8_lossy(&signed.stderr).trim().to_string();
        if attempt < SIGN_ATTEMPTS {
            std::thread::sleep(backoff * attempt);
        }
    }
    Err(format!(
        "codesign with \"{}\" failed {SIGN_ATTEMPTS} times: {last}",
        id.name
    ))
}

fn loaded(tools: &Tools, service: &str) -> bool {
    run(Command::new(&tools.launchctl).args(["print", service])).is_ok_and(|o| o.status.success())
}

/// Stops and unloads the agent, if loaded, and waits up to `wait` for it
/// to go.
fn bootout(tools: &Tools, uid: u32, wait: Duration) -> Result<()> {
    bootout_label(tools, uid, LABEL, wait)
}

fn bootout_label(tools: &Tools, uid: u32, label: &str, wait: Duration) -> Result<()> {
    let service = format!("gui/{uid}/{label}");
    // Fails when it is not loaded, which is fine.
    run(Command::new(&tools.launchctl).args(["bootout", &service]))?;
    let deadline = Instant::now() + wait;
    while loaded(tools, &service) {
        if Instant::now() >= deadline {
            return Err(format!(
                "the running {label} did not stop within {:.1} s",
                wait.as_secs_f32()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// The log folder, mode 0700 (tightened if it already exists).
fn make_log_dir(dir: &Path) -> Result<()> {
    vitruvian_relay_connector::state::ensure_private_dir(dir)
}

/// Removes a file, link or folder; nothing there is fine.
fn remove_path(p: &Path) -> Result<()> {
    let r = match std::fs::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => Err(e),
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(p),
        Ok(_) => std::fs::remove_file(p),
    };
    r.map_err(|e| format!("remove {}: {e}", p.display()))
}

/// Runs `vrelay agents install` (or `uninstall`) with the installed binary,
/// as the person whose home this is, and says what it printed. Best effort:
/// whatever happens, the install goes on and succeeds. `vrelay agents`
/// writes its own line to `agents.log`.
fn agents(i: &Install, p: &Paths, what: &str, out: &mut dyn Write) {
    let mut cmd = Command::new(&p.bin);
    cmd.args(["agents", what]).env("HOME", &i.home);
    if what == "install" {
        // The binary just installed, whatever `current_exe` would say.
        cmd.arg("--command").arg(&p.bin);
    }
    match run_agents(&mut cmd, i.timing.agents_wait) {
        Ok(text) => {
            say(out, "Agents:");
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                say(out, &format!("  {}", line.trim_start()));
            }
        }
        Err(e) => say(
            out,
            &format!(
                "warning: vrelay is installed, but its plugin could not be set up in your \
                 agents: {e}. Run `{} agents {what}` to try again.",
                p.bin.display()
            ),
        ),
    }
}

/// Runs `vrelay agents uninstall`; returns the warning if it failed (it has
/// been said once already, and the caller says it again last).
fn agents_uninstall(home: &Path, p: &Paths, wait: Duration, out: &mut dyn Write) -> Option<String> {
    if !p.bin.is_file() {
        say(
            out,
            &format!(
                "vrelay is not at {}, so its plugin was not removed from your agents.",
                p.bin.display()
            ),
        );
        return None;
    }
    let mut cmd = Command::new(&p.bin);
    cmd.args(["agents", "uninstall"]).env("HOME", home);
    match run_agents(&mut cmd, wait) {
        Ok(text) => {
            say(out, "Agents:");
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                say(out, &format!("  {}", line.trim_start()));
            }
            None
        }
        Err(e) => {
            let warning = format!(
                "warning: the vrelay plugin could not be removed from your agents: {e}. \
                 Run `{} agents uninstall` before removing vrelay, or remove it by hand.",
                p.bin.display()
            );
            say(out, &warning);
            Some(warning)
        }
    }
}

/// What `vrelay agents ...` printed, or why it failed.
fn run_agents(cmd: &mut Command, wait: Duration) -> Result<String> {
    let o = output_within(cmd, wait, 1 << 16)
        .map_err(|e| format!("could not run it: {e}"))?
        .ok_or_else(|| format!("it did not finish within {wait:?}"))?;
    let stdout = String::from_utf8_lossy(&o.stdout).to_string();
    if o.status.success() {
        return Ok(stdout);
    }
    let stderr = String::from_utf8_lossy(&o.stderr);
    // What it printed (the per-agent lines, which say what failed and in which
    // file) and what it said last (how many failed).
    let said = [stdout.trim(), stderr.trim()]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Err(format!("it {}: {}", o.status, said.replace('\n', " | ")))
}

fn say(out: &mut dyn Write, line: &str) {
    let _ = writeln!(out, "{line}");
}

/// For `launchctl`, `codesign`, `security` and `plutil`, which return at
/// once. `node` goes through [`output_within`], which has a time limit.
fn run(cmd: &mut Command) -> Result<Output> {
    cmd.stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", cmd.get_program().to_string_lossy()))
}

pub const USAGE: &str = "usage: bazel run //apps/suites/vitruvian-relay/connector/scripts:install \
                         [-- [--unsigned] [--node /absolute/path/to/node] [--setup-app <zip or .app>]]\n       \
                         install --from <unpacked release folder> [--node /absolute/path/to/node]\n       \
                         install --verify-payload <unpacked release folder>\n       \
                         install --uninstall";

/// What the `install` and `uninstall` binaries take from their process. The
/// binaries pass the real ones; a test passes fakes and runs the same entry
/// point, arguments and environment included.
pub struct Entry<'a> {
    /// The environment: `HOME`, `PATH`, `VRELAY_UPDATING` ([`UPDATING_ENV`]),
    /// `VRELAY_HOME`, `RUNFILES_DIR`, `BUILD_WORKSPACE_DIRECTORY`.
    pub env: &'a dyn Fn(&str) -> Option<OsString>,
    /// The person running it; an error off macOS or as root.
    pub uid: &'a dyn Fn() -> Result<u32>,
    /// The running binary, beside which Bazel puts its runfiles.
    pub exe: Option<PathBuf>,
    pub tools: Tools,
    /// The hashes this installer was sealed with ([`payload::baked`]).
    pub payload: Result<Option<payload::Expected>>,
    pub timing: Timing,
}

impl Entry<'_> {
    fn var(&self, k: &str) -> Option<String> {
        (self.env)(k).and_then(|v| v.into_string().ok())
    }

    fn home(&self) -> Result<PathBuf> {
        dc_home((self.env)("HOME"))
    }

    /// vrelay's state folder as `vrelay` itself sees it (`VRELAY_HOME`, else
    /// under this home): the lock `vrelay update` holds is in it.
    fn state_dir(&self, home: &Path) -> PathBuf {
        Config::from_lookup(|k| {
            if k == "HOME" {
                Some(home.to_string_lossy().into_owned())
            } else {
                self.var(k)
            }
        })
        .dir
    }
}

/// `install [--unsigned] [--node <path>]`, `install --from <dir> [--node
/// <path>]` (what `vrelay update` runs, with `VRELAY_UPDATING=1`), `install
/// --verify-payload <dir>` and `install --uninstall`.
pub fn run_install(args: &[String], e: &Entry, out: &mut dyn Write) -> Result<()> {
    let mut unsigned = false;
    let mut node = None;
    let mut from = None;
    let mut setup_app = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--unsigned" => unsigned = true,
            "--setup-app" => setup_app = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            "--node" => node = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            "--from" => from = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            // Only the check `--from` starts with; nothing is installed.
            "--verify-payload" if args.len() == 2 => {
                let dir = PathBuf::from(it.next().ok_or(USAGE)?);
                let expected = e.payload.clone()?.ok_or(payload::NOT_SEALED)?;
                payload::verify(&dir, &expected)?;
                say(
                    out,
                    &format!(
                        "{}: the payload is what this installer was built with",
                        dir.display()
                    ),
                );
                return Ok(());
            }
            "--uninstall" if args.len() == 1 => return run_uninstall(&[], e, out),
            _ => return Err(USAGE.into()),
        }
    }
    if from.is_some() && unsigned {
        return Err(format!(
            "--from and --unsigned cannot go together: a release is installed only with the \
             Developer ID signature it was built with.\n{USAGE}"
        ));
    }
    if from.is_some() && setup_app.is_some() {
        return Err(format!(
            "--from and --setup-app cannot go together: a release's app already holds \
             what it holds, signed.\n{USAGE}"
        ));
    }
    let uid = (e.uid)()?;
    let home = e.home()?;
    let mut inputs = match &from {
        Some(dir) => Inputs::from_release_dir(dir)?,
        None => {
            let mut runfiles = Vec::new();
            if let Some(d) = (e.env)("RUNFILES_DIR") {
                runfiles.push(PathBuf::from(d));
            }
            if let Some(exe) = &e.exe {
                let mut d = exe.clone().into_os_string();
                d.push(".runfiles");
                runfiles.push(PathBuf::from(d));
            }
            Inputs::from_runfiles(&runfiles)?
        }
    };
    // Under `bazel run` the working folder is the runfiles tree: a relative
    // path means relative to where the person ran it.
    inputs.setup_app = setup_app.map(|p| {
        if p.is_absolute() {
            p
        } else {
            e.var("BUILD_WORKING_DIRECTORY")
                .map_or_else(|| PathBuf::from("."), PathBuf::from)
                .join(p)
        }
    });
    // Under `bazel run`, the checkout: a node from in there would not last.
    let workspace = (e.env)("BUILD_WORKSPACE_DIRECTORY").map(PathBuf::from);
    let path = e.var("PATH");
    let node = resolve_node(node.as_deref(), path.as_deref(), workspace.as_deref())?;
    let state_dir = e.state_dir(&home);
    install(
        &Install {
            home,
            state_dir,
            uid,
            inputs,
            tools: e.tools.clone(),
            node,
            unsigned,
            from_release: from.is_some(),
            payload: match &e.payload {
                Ok(p) => p.clone(),
                // A damaged slot only matters to an install that needs it.
                Err(err) if from.is_some() => return Err(err.clone()),
                Err(_) => None,
            },
            // `vrelay update` runs this, from its own LaunchAgent.
            updating: (e.env)(UPDATING_ENV).is_some_and(|v| v == "1"),
            workspace,
            timing: e.timing,
        },
        out,
    )
}

/// `uninstall` (and `install --uninstall`).
pub fn run_uninstall(args: &[String], e: &Entry, out: &mut dyn Write) -> Result<()> {
    if !args.is_empty() {
        return Err(
            "usage: bazel run //apps/suites/vitruvian-relay/connector/scripts:uninstall".into(),
        );
    }
    let uid = (e.uid)()?;
    let home = e.home()?;
    let state_dir = e.state_dir(&home);
    uninstall_with(&home, &state_dir, uid, &e.tools, &e.timing, out)
}

/// Stops and unloads both agents and removes `~/.local/share/vrelay` (the
/// app, the link to it and the package) and the plists. Keeps the sign-in,
/// the device key, the rules and the logs.
pub fn uninstall(
    home: &Path,
    state_dir: &Path,
    uid: u32,
    tools: &Tools,
    out: &mut dyn Write,
) -> Result<()> {
    uninstall_with(home, state_dir, uid, tools, &Timing::default(), out)
}

/// [`uninstall`] with its waits given.
pub fn uninstall_with(
    home: &Path,
    state_dir: &Path,
    uid: u32,
    tools: &Tools,
    timing: &Timing,
    out: &mut dyn Write,
) -> Result<()> {
    // Not while an update or an install is at work in the same files.
    let _lock = take_lock(state_dir, timing.lock_wait)?;
    let p = Paths::for_home(home);
    let wait = timing.bootout(std::fs::read_to_string(&p.plist).ok().as_deref());
    // The agents' plugins first: they are removed by the vrelay that put
    // them there, which is about to go.
    let agents_warning = agents_uninstall(home, &p, timing.agents_wait, out);
    // The update agent first: it must not start an update while this runs.
    bootout_label(tools, uid, UPDATE_LABEL, timing.bootout(None))?;
    bootout(tools, uid, wait)?;
    remove_path(&p.update_plist)?;
    remove_path(&p.plist)?;
    remove_path(&p.share)?;
    let state = Config::from_lookup(|k| (k == "HOME").then(|| home.to_string_lossy().into()));
    say(
        out,
        &format!(
            "Removed the LaunchAgents {LABEL} and {UPDATE_LABEL}, and {}.",
            p.share.display()
        ),
    );
    say(
        out,
        &format!(
            "Kept the sign-in, device key and rules in {} and the logs in {}.",
            state.dir.display(),
            p.log_dir.display()
        ),
    );
    // The warning from the agents step again, last, where it is not lost
    // among what the rest of the uninstall printed.
    if let Some(w) = agents_warning {
        say(out, "");
        say(out, &w);
    }
    Ok(())
}

#[cfg(test)]
mod bundle_tests;
#[cfg(test)]
mod mcpb_tests;
#[cfg(test)]
mod package_tests;
#[cfg(test)]
mod payload_tests;
#[cfg(test)]
mod publish_tests;
#[cfg(test)]
mod server_json_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod workflow_tests;
