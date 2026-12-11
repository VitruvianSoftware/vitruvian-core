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

//! `vrelay update`: install the newest release by itself.
//!
//! The steps, in order, and what each one stops:
//!
//! 1. `VRELAY_AUTO_UPDATE=0`, or `vrelay update --disable`: nothing runs.
//! 2. Not an Apple silicon Mac: refused (the release is `darwin-arm64` only).
//! 3. The newest `vitruvian-relay-connector-v*` tag, read the way `git
//!    ls-remote` reads it: one git protocol v2 `ls-refs` request to
//!    `github.com/<repo>.git`, asking only for refs under that prefix. Not
//!    GitHub's REST API (`api.github.com`), which allows an unauthenticated
//!    caller 60 requests an hour per public address, shared by every machine
//!    behind it. A tag that is not exactly `MAJOR.MINOR.PATCH` is never
//!    chosen. The URLs after this are built from the parsed version, never
//!    from anything GitHub said.
//! 4. Not newer than this build: nothing to do. Older: refused (a downgrade).
//! 5. The tarball and its `.sha256` go to a new 0700 folder. The checksum must
//!    match, and name this tarball.
//! 6. Unpacked: the folder must be `vrelay-<version>/` and nothing else.
//! 7. `vrelay` and `install` pass `codesign --verify --strict` and carry the
//!    same Team ID as the running binary (an unsigned running binary updates
//!    nothing).
//! 8. The staged `vrelay version` says the version the tag says (a signed
//!    older build under a newer tag is a downgrade, whoever signed it).
//! 9. The staged `install --from <folder>` runs. It first recomputes the
//!    hashes of the unsigned `node_modules/` and `plugin/` and compares them
//!    with the ones sealed into the (signed) `install`; any difference ends it
//!    before anything is copied. Then it keeps the sign-in, the device key and
//!    the rules, checks search works before it stops the agent, and puts the
//!    old files back if loading the new ones fails.
//!
//! GitHub answering 403 or 429 (a rate limit), or not answering at all (no
//! network, DNS, a timeout), is not a failure: the run ends as
//! [`Outcome::TryLater`] and the next one asks again.
//!
//! Each attempt is one line in `update.log`. Everything outside this process
//! (GitHub, `codesign`, `gzip`, the installer) comes in through [`Host`], so
//! the tests run every step against fakes.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::proc::output_within;
use crate::version::{parse_banner, parse_tag, Version, TAG_PREFIX};
use crate::Result;

/// The repository whose releases carry the connector.
pub const REPO: &str = "VitruvianSoftware/vitruvian-core";
/// The only platform a release is built for.
pub const PLATFORM: &str = "darwin-arm64";
/// Largest tarball taken (the real one is well under half this).
pub const MAX_TARBALL_BYTES: u64 = 512 * 1024 * 1024;
/// Largest `.sha256` taken.
pub const MAX_CHECKSUM_BYTES: u64 = 4096;
/// Largest `ls-refs` answer read (the real one is a few hundred bytes).
const MAX_REFS_BYTES: u64 = 1024 * 1024;
/// `update.log` moves to `update.log.1` once past this.
pub const LOG_MAX_BYTES: u64 = 256 * 1024;
/// How long an update waits for the Mac to be free of calls before it goes
/// ahead anyway.
pub const MAX_DEFER_SECS: u64 = 24 * 60 * 60;
/// The environment variable that turns updates off when it is `0`.
pub const ENV_SWITCH: &str = "VRELAY_AUTO_UPDATE";
/// Set by `vrelay update` for the installer it runs, which must not stop the
/// update agent (it is its own parent).
pub const ENV_UPDATING: &str = "VRELAY_UPDATING";

pub fn tarball_name(v: &Version) -> String {
    format!("vrelay-{v}-{PLATFORM}.tar.gz")
}

pub fn checksum_name(v: &Version) -> String {
    format!("{}.sha256", tarball_name(v))
}

/// The one folder a release tarball holds.
pub fn folder_name(v: &Version) -> String {
    format!("vrelay-{v}")
}

/// Where the git repository (for the list of tags) and the release downloads
/// are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub git: String,
    pub download: String,
}

impl Source {
    /// GitHub. Neither is `api.github.com`: both are the ones `git` and a
    /// browser use, which are not held to the REST API's hourly limit.
    pub fn github() -> Source {
        Source {
            git: "https://github.com".into(),
            download: "https://github.com".into(),
        }
    }

    /// The git smart-HTTP endpoint a protocol v2 `ls-refs` is sent to.
    fn upload_pack_url(&self) -> String {
        format!("{}/{REPO}.git/git-upload-pack", self.git)
    }

    fn asset_url(&self, v: &Version, asset: &str) -> String {
        format!(
            "{}/{REPO}/releases/download/{}/{asset}",
            self.download,
            v.tag()
        )
    }
}

/// What a download found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fetched {
    Saved,
    NotFound,
}

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    /// GitHub said 403 or 429 (its rate limit, for an unauthenticated
    /// caller): not a fault, try again later.
    RateLimited(String),
    /// GitHub did not answer (no network, DNS, a refused connection, a
    /// timeout): not a fault of the release, try again later.
    Unreachable(String),
    Failed(String),
}

impl From<String> for NetError {
    fn from(s: String) -> NetError {
        NetError::Failed(s)
    }
}

/// What `codesign -dvv` says about a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SigningInfo {
    /// The signing certificate (the first `Authority=` line).
    pub authority: Option<String>,
    /// `TeamIdentifier=`; `None` when it says `not set` (an ad-hoc signature).
    pub team_id: Option<String>,
}

impl SigningInfo {
    pub fn developer_id(&self) -> bool {
        self.authority
            .as_deref()
            .is_some_and(|a| a.starts_with("Developer ID Application:"))
    }
}

/// Reads `codesign -dvv` output (it goes to stderr).
pub fn parse_signing_info(text: &str) -> SigningInfo {
    let mut info = SigningInfo::default();
    for line in text.lines() {
        if let Some(a) = line.strip_prefix("Authority=") {
            // The leaf certificate comes first; the chain follows.
            info.authority.get_or_insert_with(|| a.trim().to_string());
        } else if let Some(t) = line.strip_prefix("TeamIdentifier=") {
            let t = t.trim();
            if !t.is_empty() && t != "not set" {
                info.team_id = Some(t.to_string());
            }
        }
    }
    info
}

/// Everything the update asks of the outside world.
pub trait Host {
    /// `(std::env::consts::OS, std::env::consts::ARCH)`.
    fn platform(&self) -> (String, String);
    /// POSTs a git protocol v2 request (see [`ls_refs_request`]) to a
    /// `git-upload-pack` URL, and returns the answer's bytes.
    fn git_upload_pack(&self, url: &str, request: &[u8]) -> std::result::Result<Vec<u8>, NetError>;
    /// Saves `url` to `dest` (a new file), taking at most `max_bytes`.
    fn download(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: u64,
    ) -> std::result::Result<Fetched, NetError>;
    /// `codesign --verify --strict -R=<requirement>`: valid, and satisfying
    /// the code requirement (see [`developer_id_requirement`]).
    fn verify_signature(&self, path: &Path, requirement: &str) -> Result<()>;
    /// `codesign -dvv`.
    fn signing_info(&self, path: &Path) -> Result<SigningInfo>;
    /// Reads a `.tar.gz` with [`crate::tarcheck`] (one reader, which validates
    /// it all and then writes it) and unpacks it into the existing folder `into`. `top` is the one folder
    /// it may hold.
    fn unpack(&self, tarball: &Path, into: &Path, top: &str) -> Result<()>;
    /// The CPU a binary is built for, as `arm64`, `x86_64`, `universal` or
    /// `unknown` (from its Mach-O header; the file is not run).
    fn binary_arch(&self, path: &Path) -> Result<String>;
    /// What the staged `vrelay version` prints.
    fn staged_version(&self, vrelay: &Path) -> Result<String>;
    /// Runs `install --from <from>` (with `--node <node>` when given).
    fn install(&self, install: &Path, from: &Path, node: Option<&Path>) -> Result<()>;
    /// The running `vrelay`.
    fn running_exe(&self) -> Result<PathBuf>;
}

pub struct Options {
    /// This build's version.
    pub current: Version,
    /// The state folder: the off switch and the lock live here.
    pub state_dir: PathBuf,
    /// Where `update.log` goes.
    pub log_dir: PathBuf,
    /// A new 0700 folder is made in here for the download.
    pub tmp_root: PathBuf,
    pub source: Source,
    /// The installed `node` (from `bridge.json`), passed to the installer
    /// when it is still there.
    pub node: Option<PathBuf>,
    /// The value of `VRELAY_AUTO_UPDATE`.
    pub env_switch: Option<String>,
    /// Now, as a Unix time (the deferral below is measured in it).
    pub now: u64,
    /// How many calls `vrelay run` says are in flight right now (from
    /// `status.json`); 0 when it is not running or says nothing.
    pub calls_in_flight: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Install the newest release.
    Update,
    /// Only look (`--check`), and say.
    Check,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Updates are off; the text says how.
    Off(String),
    /// No release has been published yet.
    NoRelease,
    UpToDate(Version),
    /// `--check`: a newer release exists.
    Available {
        current: Version,
        latest: Version,
    },
    /// The tag exists but its files are not on the release (yet).
    NotPublished(Version),
    Updated {
        from: Version,
        to: Version,
    },
    /// Another `vrelay update` is running.
    Busy,
    /// A call is running through this Mac; the update waits for a quiet moment
    /// (at most [`MAX_DEFER_SECS`]) so it does not cut the call off.
    Deferred {
        calls: u64,
        since: u64,
    },
    /// GitHub is rate limiting this Mac (403 or 429), or cannot be reached.
    /// Nothing is wrong with the release; the next run (6 hours on) asks
    /// again. The text says which.
    TryLater(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// A check said no. Nothing was installed.
    Refused(String),
    /// Something broke (the network, the disk, the installer).
    Failed(String),
}

impl Failure {
    pub fn message(&self) -> &str {
        match self {
            Failure::Refused(m) | Failure::Failed(m) => m,
        }
    }
}

/// What one run came to.
pub type Done = std::result::Result<Outcome, Failure>;

fn refused<T>(msg: impl Into<String>) -> std::result::Result<T, Failure> {
    Err(Failure::Refused(msg.into()))
}

fn failed(msg: impl Into<String>) -> Failure {
    Failure::Failed(msg.into())
}

/// A network result: the value, or the early end of the run (a rate limit, or
/// GitHub not answering, is "try later", not a failure).
macro_rules! net {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(NetError::RateLimited(why) | NetError::Unreachable(why)) => {
                return Ok(Outcome::TryLater(why))
            }
            Err(NetError::Failed(why)) => return Err(failed(why)),
        }
    };
}

/// Why updates are off, if they are: `VRELAY_AUTO_UPDATE` is `0` (also
/// `false`, `off` or `no`), or `vrelay update --disable` left its marker.
pub fn off_reason(state_dir: &Path, env_switch: Option<&str>) -> Option<String> {
    if let Some(v) = env_switch {
        if ["0", "false", "off", "no"].contains(&v.trim().to_ascii_lowercase().as_str()) {
            return Some(format!(
                "{ENV_SWITCH}={} is set in the environment",
                v.trim()
            ));
        }
    }
    off_marker(state_dir).exists().then(|| {
        "turned off with `vrelay update --disable` (`vrelay update --enable` turns it on)".into()
    })
}

/// Holds the time an update was first put off for a call in progress.
pub const DEFER_MARKER: &str = ".update-deferred-since";

pub fn off_marker(state_dir: &Path) -> PathBuf {
    state_dir.join("auto-update-off")
}

/// `vrelay update --disable` / `--enable`.
pub fn set_enabled(state_dir: &Path, enabled: bool) -> Result<()> {
    let marker = off_marker(state_dir);
    if enabled {
        match std::fs::remove_file(&marker) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("remove {}: {e}", marker.display())),
        }
    } else {
        crate::state::write_private(&marker, b"vrelay update --enable turns updates back on\n")
    }
}

/// Held while an update runs; a second `vrelay update` does not start.
pub struct UpdateLock(#[allow(dead_code)] std::fs::File);

/// `None` when another `vrelay update` holds it.
pub fn update_lock(state_dir: &Path) -> Result<Option<UpdateLock>> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    crate::state::ensure_dir(state_dir)?;
    let path = state_dir.join(".update.lock");
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("open {}: {e}", path.display()))?;
    loop {
        // SAFETY: flock on a descriptor we own.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(Some(UpdateLock(f)));
        }
        let e = std::io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::EWOULDBLOCK) => return Ok(None),
            _ => return Err(format!("lock {}: {e}", path.display())),
        }
    }
}

/// [`update_lock`], waiting up to `wait` for whoever holds it (an update, an
/// install or an uninstall) to finish.
pub fn lock_waiting(state_dir: &Path, wait: Duration) -> Result<UpdateLock> {
    let deadline = std::time::Instant::now() + wait;
    loop {
        if let Some(l) = update_lock(state_dir)? {
            return Ok(l);
        }
        if std::time::Instant::now() >= deadline {
            return Err(format!(
                "another vrelay update, install or uninstall is running (it holds {}) and did \
                 not finish within {:.0} s",
                state_dir.join(".update.lock").display(),
                wait.as_secs_f32()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// How old a `vrelay-update-*` folder is before the next update sweeps it.
pub const STALE_SCRATCH_SECS: u64 = 24 * 3600;
/// What every scratch folder's name starts with.
const SCRATCH_PREFIX: &str = "vrelay-update-";

/// `vrelay-update-<pid>-<nanos>`, exactly: digits, a dash, digits.
fn is_scratch_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(SCRATCH_PREFIX) else {
        return false;
    };
    match rest.split_once('-') {
        Some((pid, nanos)) => {
            !pid.is_empty()
                && !nanos.is_empty()
                && pid.bytes().all(|b| b.is_ascii_digit())
                && nanos.bytes().all(|b| b.is_ascii_digit())
        }
        None => false,
    }
}

/// Removes the scratch folders an earlier update left behind (it was killed
/// before it cleaned up; each holds the downloaded tarball, the unpacked tree
/// and its spool, hundreds of megabytes). Only a real folder (a link is never
/// followed, and never removed through), owned by this user, named exactly as
/// [`Scratch::new`] names them, in `root`, and last changed more than
/// [`STALE_SCRATCH_SECS`] before `now`. Returns how many it removed.
pub fn sweep_stale_scratch(root: &Path, now: u64) -> usize {
    // SAFETY: geteuid has no preconditions.
    let me = unsafe { libc::geteuid() };
    sweep_stale_scratch_owned_by(root, now, me)
}

/// [`sweep_stale_scratch`] for folders owned by `owner` (tests name another
/// user, who cannot be made to own a folder here).
pub(crate) fn sweep_stale_scratch_owned_by(root: &Path, now: u64, owner: u32) -> usize {
    use std::os::unix::fs::MetadataExt;
    let me = owner;
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let mut removed = 0;
    for e in entries.flatten() {
        let name = e.file_name();
        if !name.to_str().is_some_and(is_scratch_name) {
            continue;
        }
        let path = e.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() || meta.uid() != me {
            continue;
        }
        let changed = u64::try_from(meta.mtime()).unwrap_or(u64::MAX);
        if changed.saturating_add(STALE_SCRATCH_SECS) > now {
            continue;
        }
        if std::fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// A folder made new for one update, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(root: &Path) -> Result<Scratch> {
        use std::os::unix::fs::DirBuilderExt;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let dir = root.join(format!("vrelay-update-{}-{nanos}", std::process::id()));
        // Not recursive: it must not exist, so a folder or link someone put
        // there first is an error, never used.
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|e| format!("create {}: {e}", dir.display()))?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One git pkt-line: four hex digits giving the length (themselves included),
/// then the payload.
pub fn pkt_line(payload: &[u8]) -> Vec<u8> {
    let mut out = format!("{:04x}", payload.len() + 4).into_bytes();
    out.extend_from_slice(payload);
    out
}

/// The git protocol v2 request for the release tags, and nothing else:
/// `command=ls-refs`, then `ref-prefix refs/tags/vitruvian-relay-connector-v`.
/// No `peel` and no `symrefs`: only names (and their object ids) come back.
pub fn ls_refs_request() -> Vec<u8> {
    let mut out = pkt_line(b"command=ls-refs\n");
    out.extend_from_slice(b"0001"); // delimiter: the arguments follow
    out.extend_from_slice(&pkt_line(
        format!("ref-prefix refs/tags/{TAG_PREFIX}\n").as_bytes(),
    ));
    out.extend_from_slice(b"0000"); // flush: the end
    out
}

/// The ref names in an `ls-refs` answer: pkt-lines of `<object id> <name>`
/// (attributes after the name are ignored), ended by a flush (`0000`).
/// Anything else (an `ERR` line, a web page, a cut-off answer) is an error,
/// never a list.
pub fn parse_ls_refs(answer: &[u8]) -> Result<Vec<String>> {
    const NOT_GIT: &str = "GitHub's answer to ls-refs is not a git ref list";
    let mut rest = answer;
    let mut names = Vec::new();
    loop {
        if rest.len() < 4 {
            return Err(format!("{NOT_GIT}: it ends before its last line"));
        }
        let len = std::str::from_utf8(&rest[..4])
            .ok()
            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|h| usize::from_str_radix(h, 16).ok())
            .ok_or_else(|| {
                let start: String = String::from_utf8_lossy(&rest[..rest.len().min(60)])
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                format!("{NOT_GIT} (it starts {start:?})")
            })?;
        match len {
            0 => {
                // Flush: the end of the list.
                rest = &rest[4..];
                break;
            }
            1..=3 => return Err(format!("{NOT_GIT}: unexpected special line {len:04x}")),
            _ => {}
        }
        if len > rest.len() {
            return Err(format!("{NOT_GIT}: a line runs past the end"));
        }
        let line = std::str::from_utf8(&rest[4..len])
            .map_err(|_| format!("{NOT_GIT}: a line is not text"))?;
        rest = &rest[len..];
        let line = line.strip_suffix('\n').unwrap_or(line);
        if let Some(msg) = line.strip_prefix("ERR ") {
            return Err(format!("GitHub refused the ls-refs request: {msg}"));
        }
        let mut parts = line.split(' ');
        let oid = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("");
        if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!(
                "{NOT_GIT}: {line:?} does not start with an object id"
            ));
        }
        if name.is_empty() {
            return Err(format!("{NOT_GIT}: {line:?} names no ref"));
        }
        names.push(name.to_string());
    }
    if !rest.is_empty() {
        return Err(format!("{NOT_GIT}: there is more after its end"));
    }
    Ok(names)
}

/// The highest `MAJOR.MINOR.PATCH` among the release tags in an `ls-refs`
/// answer. Refs that are not `refs/tags/vitruvian-relay-connector-v*` are
/// passed over (the prefix was asked for, but is not trusted), and so are tags
/// that are not plain versions (`-rc.1`, `-vnext`). `None` when there are no
/// release tags; an error when there are and none is a version.
pub fn newest_tag(answer: &[u8]) -> Result<Option<Version>> {
    let mut best = None;
    let mut skipped = Vec::new();
    for name in parse_ls_refs(answer)? {
        let Some(tag) = name.strip_prefix("refs/tags/") else {
            continue;
        };
        if !tag.starts_with(TAG_PREFIX) {
            continue;
        }
        match parse_tag(tag) {
            Ok(v) => best = best.max(Some(v)),
            Err(_) => skipped.push(tag.to_string()),
        }
    }
    if best.is_none() && !skipped.is_empty() {
        return Err(format!(
            "every vrelay tag is a version this connector will not install ({}): \
             a release tag is {TAG_PREFIX}MAJOR.MINOR.PATCH",
            skipped.join(", ")
        ));
    }
    Ok(best)
}

/// The SHA-256 in a `.sha256` file for `asset`: `<64 hex>  <name>` (what
/// `shasum -a 256` prints; the name may be left out). A name that is not
/// `asset` is refused: the file is for something else.
pub fn parse_checksum(text: &str, asset: &str) -> Result<String> {
    let line = text.lines().next().unwrap_or("").trim();
    let mut parts = line.split_whitespace();
    let hash = parts.next().unwrap_or("");
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{asset}.sha256 does not start with a SHA-256"));
    }
    if let Some(name) = parts.next() {
        let name = name.trim_start_matches('*');
        let name = name.strip_prefix("./").unwrap_or(name);
        if name != asset || parts.next().is_some() {
            return Err(format!("{asset}.sha256 is for {name:?}, not {asset}"));
        }
    }
    Ok(hash.to_ascii_lowercase())
}

/// The CPU named by the first 8 bytes of a file: `arm64` or `x86_64` for a
/// 64-bit Mach-O of that CPU, `universal` for a fat file, else `unknown`.
pub fn macho_arch(head: &[u8; 8]) -> &'static str {
    if head[..4] == [0xcf, 0xfa, 0xed, 0xfe] {
        match u32::from_le_bytes([head[4], head[5], head[6], head[7]]) {
            0x0100_000c => "arm64",
            0x0100_0007 => "x86_64",
            _ => "unknown",
        }
    } else if head[..4] == [0xca, 0xfe, 0xba, 0xbe] || head[..4] == [0xca, 0xfe, 0xba, 0xbf] {
        "universal"
    } else {
        "unknown"
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

/// A SHA-256 fed in pieces.
pub struct Sha256(ring::digest::Context);

impl Sha256 {
    pub fn new() -> Sha256 {
        Sha256(ring::digest::Context::new(&ring::digest::SHA256))
    }
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }
    /// The digest, in lowercase hex.
    pub fn finish_hex(self) -> String {
        hex(self.0.finish().as_ref())
    }
    /// Feeds a whole file, read in pieces.
    pub fn update_file(&mut self, path: &Path) -> Result<()> {
        let mut f =
            std::fs::File::open(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let n = f
                .read(&mut buf)
                .map_err(|e| format!("read {}: {e}", path.display()))?;
            if n == 0 {
                return Ok(());
            }
            self.0.update(&buf[..n]);
        }
    }
}

impl Default for Sha256 {
    fn default() -> Sha256 {
        Sha256::new()
    }
}

/// The SHA-256 of a file, read in pieces.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut h = Sha256::new();
    h.update_file(path)?;
    Ok(h.finish_hex())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The app a release carries beside `vrelay` (the scripts crate's
/// `bundle::APP_NAME`; this crate cannot depend on that one).
pub const RELEASE_APP: &str = "Vitruvian Desktop Relay.app";

/// The staged release folder after unpacking: exactly `vrelay-<v>/`, holding
/// real files (not links) for the two binaries, a real folder for the app,
/// and the rest the installer needs.
pub fn check_unpacked(dir: &Path, v: &Version) -> Result<PathBuf> {
    let want = folder_name(v);
    let names: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<_>>()
        .map_err(|e| format!("read {}: {e}", dir.display()))?;
    if names != [want.clone()] {
        return Err(format!("the tarball holds {names:?}, not just {want:?}"));
    }
    let folder = dir.join(&want);
    let kind = |p: &Path| std::fs::symlink_metadata(p).map(|m| m.file_type());
    if !kind(&folder).is_ok_and(|t| t.is_dir()) {
        return Err(format!("{want} in the tarball is not a folder"));
    }
    for f in ["vrelay", "install"] {
        if !kind(&folder.join(f)).is_ok_and(|t| t.is_file()) {
            return Err(format!("{want}/{f} is missing, or is not a plain file"));
        }
    }
    for f in [
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
    ] {
        if !kind(&folder.join(f)).is_ok_and(|t| t.is_file()) {
            return Err(format!("{want}/{f} is missing"));
        }
    }
    if !kind(&folder.join("node_modules")).is_ok_and(|t| t.is_dir()) {
        return Err(format!("{want}/node_modules is missing"));
    }
    if !kind(&folder.join(RELEASE_APP)).is_ok_and(|t| t.is_dir()) {
        return Err(format!(
            "{want}/{RELEASE_APP} is missing, or is not a folder"
        ));
    }
    Ok(folder)
}

/// The code requirement a release's binary must satisfy: Apple's own chain
/// (`anchor apple generic`), a certificate for the team `team`, and that
/// certificate is a *Developer ID Application* one (the Developer ID CA
/// intermediate, and the Developer ID Application leaf extension). A binary
/// signed by the same team with an Apple Development or a Mac App Store
/// certificate does not satisfy it. `team` must be a 10-character Team ID.
pub fn developer_id_requirement(team: &str) -> Result<String> {
    if team.len() != 10
        || !team
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Err(format!("{team:?} is not a Team ID"));
    }
    Ok(format!(
        "anchor apple generic and certificate leaf[subject.OU] = \"{team}\" \
         and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
         and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
    ))
}

/// The Team ID of the running vrelay, which must be signed with a Developer ID
/// Application certificate: an update is judged against it.
fn running_team(host: &dyn Host) -> std::result::Result<String, Failure> {
    let exe = host.running_exe().map_err(failed)?;
    let info = host.signing_info(&exe).map_err(failed)?;
    match (info.developer_id(), info.team_id) {
        (true, Some(t)) => Ok(t),
        (false, Some(_)) => refused(format!(
            "{} is signed, but not with a Developer ID Application certificate, so there is \
             nothing to check an update against. Reinstall from a release (see the README) to \
             get one that updates itself",
            exe.display()
        )),
        _ => refused(format!(
            "{} is not signed with a Developer ID, so there is nothing to check an update \
             against. Reinstall from a release (see the README) to get one that updates itself",
            exe.display()
        )),
    }
}

/// Runs one update (or, with [`Mode::Check`], one look). Nothing outside the
/// scratch folder changes until the installer runs.
pub fn run(o: &Options, host: &dyn Host, mode: Mode) -> Done {
    if mode == Mode::Update {
        if let Some(why) = off_reason(&o.state_dir, o.env_switch.as_deref()) {
            return Ok(Outcome::Off(why));
        }
    }
    let (os, arch) = host.platform();
    if (os.as_str(), arch.as_str()) != ("macos", "aarch64") {
        return refused(format!(
            "releases are for Apple silicon Macs ({PLATFORM}); this is {os}/{arch}"
        ));
    }
    let _lock = match mode {
        Mode::Update => match update_lock(&o.state_dir).map_err(failed)? {
            Some(l) => Some(l),
            None => return Ok(Outcome::Busy),
        },
        Mode::Check => None,
    };
    // Whatever an earlier update that was killed left in the temp folder. Under
    // the lock: no other update is running.
    if mode == Mode::Update {
        sweep_stale_scratch(&o.tmp_root, o.now);
    }

    let refs = net!(host.git_upload_pack(&o.source.upload_pack_url(), &ls_refs_request()));
    let latest = match newest_tag(&refs).map_err(Failure::Refused)? {
        Some(v) => v,
        None => return Ok(Outcome::NoRelease),
    };
    match latest.cmp(&o.current) {
        std::cmp::Ordering::Equal => {
            // Caught up some other way: there is nothing left to wait for.
            if mode == Mode::Update {
                let _ = std::fs::remove_file(o.state_dir.join(DEFER_MARKER));
            }
            return Ok(Outcome::UpToDate(latest));
        }
        std::cmp::Ordering::Less => {
            return refused(format!(
                "the newest release, {latest}, is older than this vrelay, {}: not going back",
                o.current
            ))
        }
        std::cmp::Ordering::Greater => {}
    }
    if mode == Mode::Check {
        return Ok(Outcome::Available {
            current: o.current,
            latest,
        });
    }
    // Before downloading anything: this vrelay must be one an update can be
    // judged against.
    let team = running_team(host)?;

    // An update stops desktop-commander, which cuts off a call in progress.
    // Wait for a quiet moment, but not for ever.
    if o.calls_in_flight > 0 {
        let marker = o.state_dir.join(DEFER_MARKER);
        let since = std::fs::read_to_string(&marker)
            .ok()
            .and_then(|t| t.trim().parse::<u64>().ok())
            .filter(|s| *s <= o.now)
            .unwrap_or(o.now);
        if since == o.now {
            crate::state::write_private(&marker, o.now.to_string().as_bytes()).map_err(failed)?;
        }
        if o.now - since < MAX_DEFER_SECS {
            return Ok(Outcome::Deferred {
                calls: o.calls_in_flight,
                since,
            });
        }
    }
    // The marker stays until the update has gone in: a run that ends in
    // something transient (GitHub's rate limit, a missing file, the network)
    // must not give the next busy spell a fresh 24 hours.

    let scratch = Scratch::new(&o.tmp_root).map_err(failed)?;
    let tar_name = tarball_name(&latest);
    let sum_name = checksum_name(&latest);
    let sum_path = scratch.0.join(&sum_name);
    let tar_path = scratch.0.join(&tar_name);
    let sum_url = o.source.asset_url(&latest, &sum_name);
    if net!(host.download(&sum_url, &sum_path, MAX_CHECKSUM_BYTES)) == Fetched::NotFound {
        return Ok(Outcome::NotPublished(latest));
    }
    let tar_url = o.source.asset_url(&latest, &tar_name);
    if net!(host.download(&tar_url, &tar_path, MAX_TARBALL_BYTES)) == Fetched::NotFound {
        return Ok(Outcome::NotPublished(latest));
    }

    let want = std::fs::read_to_string(&sum_path)
        .map_err(|e| failed(format!("read {sum_name}: {e}")))
        .and_then(|t| parse_checksum(&t, &tar_name).map_err(Failure::Refused))?;
    let have = sha256_file(&tar_path).map_err(failed)?;
    if have != want {
        return refused(format!(
            "{tar_name} does not match its checksum (expected {want}, got {have})"
        ));
    }

    let unpacked = scratch.0.join("unpacked");
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&unpacked)
            .map_err(|e| failed(format!("create {}: {e}", unpacked.display())))?;
    }
    // The archive is read, and refused if unsafe, before a byte of it is written.
    host.unpack(&tar_path, &unpacked, &folder_name(&latest))
        .map_err(|e| Failure::Refused(format!("the release tarball was not unpacked: {e}")))?;
    let folder = check_unpacked(&unpacked, &latest).map_err(Failure::Refused)?;

    let requirement = developer_id_requirement(&team).map_err(Failure::Refused)?;
    for name in ["vrelay", "install"] {
        let bin = folder.join(name);
        host.verify_signature(&bin, &requirement).map_err(|e| {
            Failure::Refused(format!(
                "{name} in the release is not a validly signed Developer ID Application \
                 binary of team {team}: {e}"
            ))
        })?;
        let info = host.signing_info(&bin).map_err(failed)?;
        match (info.developer_id(), info.team_id) {
            (true, Some(t)) if t == team => {}
            (_, Some(t)) if t != team => {
                return refused(format!(
                    "{name} in the release is signed by team {t}, not by team {team}, \
                     which signed this vrelay"
                ))
            }
            (false, Some(_)) => {
                return refused(format!(
                    "{name} in the release is not signed with a Developer ID Application \
                     certificate"
                ))
            }
            _ => return refused(format!("{name} in the release has no Team ID")),
        }
    }
    // Before either is run: they are for this CPU.
    for name in ["vrelay", "install"] {
        let arch = host.binary_arch(&folder.join(name)).map_err(failed)?;
        if arch != "arm64" {
            return refused(format!(
                "{name} in the release is built for {arch}, not arm64 (Apple silicon)"
            ));
        }
    }

    let staged = host
        .staged_version(&folder.join("vrelay"))
        .and_then(|out| parse_banner(&out))
        .map_err(Failure::Refused)?;
    if staged != latest {
        return refused(format!(
            "the release is tagged {latest} but its vrelay says it is {staged}"
        ));
    }

    let node = o.node.as_deref().filter(|n| n.is_file());
    host.install(&folder.join("install"), &folder, node)
        .map_err(failed)?;
    let _ = std::fs::remove_file(o.state_dir.join(DEFER_MARKER));
    Ok(Outcome::Updated {
        from: o.current,
        to: latest,
    })
}

/// What `vrelay update` says, and the line it logs.
pub fn describe(r: &Done) -> String {
    match r {
        Ok(Outcome::Off(why)) => format!("skipped: auto-update is off: {why}"),
        Ok(Outcome::NoRelease) => "no release has been published yet".into(),
        Ok(Outcome::UpToDate(v)) => format!("up to date at {v}"),
        Ok(Outcome::Available { current, latest }) => {
            format!("update available: {current} -> {latest} (run `vrelay update`)")
        }
        Ok(Outcome::NotPublished(v)) => {
            format!("release {v} has no files yet; will look again next time")
        }
        Ok(Outcome::Updated { from, to }) => format!("updated {from} -> {to}"),
        Ok(Outcome::Busy) => "skipped: another vrelay update is running".into(),
        Ok(Outcome::Deferred { calls, since }) => format!(
            "deferred: {calls} call(s) in progress; will update when the Mac is idle (waiting \
             since {}, goes ahead anyway after 24 h)",
            utc_stamp(*since)
        ),
        Ok(Outcome::TryLater(why)) => format!("skipped: {why}; will try again later"),
        Err(Failure::Refused(m)) => format!("refused: {m}"),
        Err(Failure::Failed(m)) => format!("failed: {m}"),
    }
}

/// `2026-12-04T10:00:00Z` for a Unix time.
pub fn utc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

pub fn log_path(log_dir: &Path) -> PathBuf {
    log_dir.join("update.log")
}

/// Adds one line to `update.log` (mode 0600, in the 0700 log folder). Past
/// [`LOG_MAX_BYTES`] the old log moves to `update.log.1` first.
pub fn append_log(log_dir: &Path, now: u64, current: &Version, text: &str) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    crate::state::ensure_private_dir(log_dir)?;
    let path = log_path(log_dir);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX_BYTES) {
        let _ = std::fs::rename(&path, log_dir.join("update.log.1"));
    }
    let one_line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("open {}: {e}", path.display()))?;
    writeln!(f, "{} vrelay {current}: {one_line}", utc_stamp(now))
        .map_err(|e| format!("write {}: {e}", path.display()))
}

/// The node `bridge.json` names, if it is still a file.
pub fn installed_node(home: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(home.join(crate::bridge::BRIDGE_JSON)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let node = PathBuf::from(v.get("node")?.as_str()?);
    (node.is_absolute() && node.is_file()).then_some(node)
}

/// The options for this Mac: GitHub, this build's version, the installed node.
pub fn system_options(cfg: &crate::config::Config) -> Options {
    Options {
        current: Version::current(),
        state_dir: cfg.dir.clone(),
        log_dir: cfg.log_dir.clone(),
        tmp_root: std::env::temp_dir(),
        source: Source::github(),
        node: installed_node(&cfg.home),
        env_switch: std::env::var(ENV_SWITCH).ok(),
        now: crate::state::now_unix(),
        calls_in_flight: crate::status::calls_in_flight(&cfg.dir, crate::state::now_unix()),
    }
}

/// `vrelay update --check`: what to say about the newest release, or why
/// that could not be found out. Installs nothing, writes nothing, and is not
/// logged (a look is a question, not an attempt).
pub fn check_text(cfg: &crate::config::Config, host: &dyn Host) -> Result<String> {
    let result = run(&system_options(cfg), host, Mode::Check);
    let line = describe(&result);
    match result {
        Ok(_) => Ok(line),
        Err(_) => Err(line),
    }
}

/// The real thing: GitHub over HTTPS, `codesign`, `gzip` (which only
/// decompresses) and the installer. No `tar`: the tarball is unpacked by
/// [`crate::tarcheck`], the code that validates it.
pub struct SystemHost {
    agent: ureq::Agent,
    /// `codesign` (tests give a stand-in to see how it is called).
    codesign: PathBuf,
    /// `gzip`, the only program that touches the tarball (tests give a stand-in).
    gzip: PathBuf,
    /// What [`Host::platform`] says: the real one unless a test gives another,
    /// so a test of a real run is the same on every machine.
    platform: (String, String),
}

impl SystemHost {
    pub fn new() -> SystemHost {
        // No overall limit (a slow link must be able to finish a download);
        // each connect and each wait for data has one.
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(60))
            .timeout_write(Duration::from_secs(60))
            .tls_config(crate::config::client_config())
            .user_agent(&format!("vrelay/{}", crate::version::VERSION))
            .build();
        SystemHost {
            agent,
            codesign: PathBuf::from(CODESIGN),
            gzip: PathBuf::from(crate::tarcheck::GZIP),
            platform: (
                std::env::consts::OS.to_string(),
                std::env::consts::ARCH.to_string(),
            ),
        }
    }

    /// The same, saying it runs on `os` and `arch` (as `std::env::consts`
    /// spells them). The default is the real one.
    pub fn with_platform(mut self, os: &str, arch: &str) -> SystemHost {
        self.platform = (os.to_string(), arch.to_string());
        self
    }

    /// The same, running `gzip` from `path`.
    pub fn with_gzip(mut self, path: &Path) -> SystemHost {
        self.gzip = path.to_path_buf();
        self
    }

    /// The same, running `codesign` from `path`.
    pub fn with_codesign(mut self, path: &Path) -> SystemHost {
        self.codesign = path.to_path_buf();
        self
    }

    // ureq's own error type is large; it is matched on at once by the callers.
    #[allow(clippy::result_large_err)]
    fn request(&self, url: &str) -> std::result::Result<ureq::Response, ureq::Error> {
        self.agent
            .get(url)
            .set("Accept", "application/vnd.github+json")
            .set("X-GitHub-Api-Version", "2022-11-28")
            .call()
    }
}

impl Default for SystemHost {
    fn default() -> SystemHost {
        SystemHost::new()
    }
}

/// What GitHub said, in a line: its own `message` when the answer has one.
fn said(resp: ureq::Response) -> String {
    let mut body = String::new();
    let _ = resp.into_reader().take(2048).read_to_string(&mut body);
    serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .and_then(|m| m.as_str().map(str::to_string))
        })
        .unwrap_or_else(|| body.trim().chars().take(200).collect())
}

fn http_error(url: &str, e: ureq::Error) -> NetError {
    match e {
        // GitHub's answer for a caller over a limit.
        ureq::Error::Status(code @ (403 | 429), resp) => NetError::RateLimited(format!(
            "GitHub is limiting requests from this Mac (HTTP {code} for {url}: {})",
            said(resp)
        )),
        ureq::Error::Status(code, resp) => {
            NetError::Failed(format!("GitHub answered {code} for {url} ({})", said(resp)))
        }
        ureq::Error::Transport(t) if transport_is_transient(&t) => {
            NetError::Unreachable(format!("cannot reach GitHub ({url}: {t})"))
        }
        // A bad URL, a redirect loop, a TLS or certificate fault: these do not
        // go away by waiting, so they are failures, not "try later".
        ureq::Error::Transport(t) => NetError::Failed(format!("cannot use {url}: {t}")),
    }
}

/// An I/O error that waiting may cure: a timeout, a dropped or refused
/// connection, an answer cut off part way. Not `InvalidData`, which is what a
/// TLS or certificate fault comes as.
pub fn io_is_transient(kind: std::io::ErrorKind) -> bool {
    use std::io::ErrorKind::*;
    matches!(
        kind,
        TimedOut
            | WouldBlock
            | Interrupted
            | ConnectionRefused
            | ConnectionReset
            | ConnectionAborted
            | NotConnected
            | BrokenPipe
            | UnexpectedEof
            | NetworkUnreachable
            | HostUnreachable
            | NetworkDown
    )
}

/// GitHub could not be reached, as opposed to reached and misused: DNS, a
/// proxy that would not connect, or a connection or I/O failure whose cause is
/// transient. ureq reports a failed TLS handshake as `ConnectionFailed` too,
/// with an `InvalidData` I/O error as its cause, so the cause decides.
fn transport_is_transient(t: &ureq::Transport) -> bool {
    use ureq::ErrorKind::*;
    let cause = std::error::Error::source(t)
        .and_then(|e| e.downcast_ref::<std::io::Error>())
        .map(std::io::Error::kind);
    match t.kind() {
        Dns | ProxyConnect => true,
        ConnectionFailed => cause.is_none_or(io_is_transient),
        Io => cause.is_some_and(io_is_transient),
        _ => false,
    }
}

/// An error reading an answer's body: [`NetError::Unreachable`] when it is
/// transient (see [`io_is_transient`]).
fn read_error(url: &str, e: std::io::Error) -> NetError {
    if io_is_transient(e.kind()) {
        NetError::Unreachable(format!("lost the connection to GitHub ({url}: {e})"))
    } else {
        NetError::Failed(format!("read {url}: {e}"))
    }
}

const CODESIGN: &str = "/usr/bin/codesign";

impl Host for SystemHost {
    fn platform(&self) -> (String, String) {
        self.platform.clone()
    }

    fn git_upload_pack(&self, url: &str, request: &[u8]) -> std::result::Result<Vec<u8>, NetError> {
        let resp = self
            .agent
            .post(url)
            .set("Content-Type", "application/x-git-upload-pack-request")
            .set("Accept", "application/x-git-upload-pack-result")
            // Without it GitHub speaks protocol v0, which has no ls-refs.
            .set("Git-Protocol", "version=2")
            .send_bytes(request)
            .map_err(|e| http_error(url, e))?;
        let mut body = Vec::new();
        resp.into_reader()
            .take(MAX_REFS_BYTES + 1)
            .read_to_end(&mut body)
            .map_err(|e| read_error(url, e))?;
        if body.len() as u64 > MAX_REFS_BYTES {
            return Err(NetError::Failed(format!(
                "{url} answered more than the {MAX_REFS_BYTES} bytes allowed"
            )));
        }
        Ok(body)
    }

    fn download(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: u64,
    ) -> std::result::Result<Fetched, NetError> {
        use std::os::unix::fs::OpenOptionsExt;
        let resp = match self.request(url) {
            Ok(r) => r,
            Err(ureq::Error::Status(404, _)) => return Ok(Fetched::NotFound),
            Err(e) => return Err(http_error(url, e)),
        };
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(dest)
            .map_err(|e| format!("create {}: {e}", dest.display()))?;
        // One byte past the limit tells "exactly the limit" from "more".
        let copied = std::io::copy(&mut resp.into_reader().take(max_bytes + 1), &mut file)
            .map_err(|e| read_error(url, e))?;
        if copied > max_bytes {
            return Err(NetError::Failed(format!(
                "{url} is larger than the {max_bytes} bytes allowed"
            )));
        }
        file.sync_all()
            .map_err(|e| format!("write {}: {e}", dest.display()))?;
        Ok(Fetched::Saved)
    }

    fn verify_signature(&self, path: &Path, requirement: &str) -> Result<()> {
        let out = Command::new(&self.codesign)
            .args(["--verify", "--strict"])
            // `=` marks the requirement as written out, not as a file's name.
            .arg(format!("-R={requirement}"))
            .arg(path)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {}: {e}", self.codesign.display()))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }

    fn signing_info(&self, path: &Path) -> Result<SigningInfo> {
        let out = Command::new(&self.codesign)
            .arg("-dvv")
            .arg(path)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {}: {e}", self.codesign.display()))?;
        if !out.status.success() {
            // Unsigned: nothing to read.
            return Ok(SigningInfo::default());
        }
        Ok(parse_signing_info(&String::from_utf8_lossy(&out.stderr)))
    }

    fn unpack(&self, tarball: &Path, into: &Path, top: &str) -> Result<()> {
        // Our own reader validates and writes; no other program unpacks it.
        crate::tarcheck::unpack_file_with(
            &self.gzip,
            tarball,
            into,
            &crate::tarcheck::LIMITS,
            top,
        )?;
        Ok(())
    }

    fn binary_arch(&self, path: &Path) -> Result<String> {
        let mut head = [0u8; 8];
        std::fs::File::open(path)
            .and_then(|mut f| f.read_exact(&mut head))
            .map_err(|e| format!("read {}: {e}", path.display()))?;
        Ok(macho_arch(&head).to_string())
    }

    fn staged_version(&self, vrelay: &Path) -> Result<String> {
        let out = output_within(
            Command::new(vrelay).arg("version"),
            Duration::from_secs(20),
            4096,
        )
        .map_err(|e| format!("cannot run {}: {e}", vrelay.display()))?
        .ok_or_else(|| format!("{} version did not finish", vrelay.display()))?;
        if !out.status.success() {
            return Err(format!("{} version failed", vrelay.display()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn install(&self, install: &Path, from: &Path, node: Option<&Path>) -> Result<()> {
        let mut cmd = Command::new(install);
        cmd.arg("--from").arg(from);
        if let Some(n) = node {
            cmd.arg("--node").arg(n);
        }
        cmd.env(ENV_UPDATING, "1");
        let out = output_within(&mut cmd, Duration::from_secs(600), 1 << 16)
            .map_err(|e| format!("cannot run {}: {e}", install.display()))?
            .ok_or("the installer did not finish in 10 minutes")?;
        if out.status.success() {
            return Ok(());
        }
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let tail: Vec<&str> = said.lines().rev().take(6).collect();
        Err(format!(
            "the installer failed: {}",
            tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
        ))
    }

    fn running_exe(&self) -> Result<PathBuf> {
        std::env::current_exe().map_err(|e| format!("find the running vrelay: {e}"))
    }
}
