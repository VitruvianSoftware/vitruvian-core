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

//! `vrelay update` against a fake host: every check has a test that fails
//! without it.

use crate::state::test_dir;
use crate::update::*;
use crate::version::{parse_banner, Version, TAG_PREFIX};
use crate::Result;
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

const TARBALL: &[u8] = b"not really a tarball";
const RUNNING_TEAM: &str = "TEAM123456";

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

/// What GitHub's `git-upload-pack` answers to [`ls_refs_request`]: one
/// pkt-line per ref, then a flush.
fn answer(names: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, n) in names.iter().enumerate() {
        let oid = format!("{:040x}", i + 1);
        out.extend(pkt_line(format!("{oid} {n}\n").as_bytes()));
    }
    out.extend(b"0000");
    out
}

/// [`answer`] for release tags of these versions.
fn refs(versions: &[&str]) -> Vec<u8> {
    let names: Vec<String> = versions
        .iter()
        .map(|t| format!("refs/tags/{TAG_PREFIX}{t}"))
        .collect();
    answer(&names.iter().map(String::as_str).collect::<Vec<_>>())
}

/// Everything outside the process, scripted. `Mutex`es because the trait
/// takes `&self`.
struct Fake {
    platform: (String, String),
    refs: Vec<u8>,
    /// Asset name -> bytes; a name not here is a 404.
    assets: HashMap<String, Vec<u8>>,
    /// The file name (`vrelay`, `install`, or `running`) -> its Team ID.
    teams: HashMap<&'static str, Option<&'static str>>,
    /// File names `codesign --verify` rejects.
    unverified: HashSet<&'static str>,
    banner: String,
    /// Each file's signing authority (default: a Developer ID Application).
    authorities: HashMap<&'static str, &'static str>,
    /// What codesign's `-R` does: with this on, `verify_signature` refuses a
    /// binary whose authority is not a Developer ID Application one.
    enforce_requirement: bool,
    /// Each file's CPU (default `arm64`).
    arches: HashMap<&'static str, &'static str>,
    install_error: Option<String>,
    unpack_error: Option<String>,
    requirements: Mutex<Vec<(String, String)>>,
    unpack_tops: Mutex<Vec<String>>,
    ran_version: Mutex<u32>,
    /// What `git_upload_pack` and `download` fail with, when they do.
    get_error: Option<NetError>,
    /// The bodies `git_upload_pack` was sent.
    requests: Mutex<Vec<Vec<u8>>>,
    download_error: Option<NetError>,
    /// What `unpack` makes inside the folder it is given.
    layout: fn(&Path, &Version),
    urls: Mutex<Vec<String>>,
    installs: Mutex<Vec<(PathBuf, PathBuf, Option<PathBuf>)>>,
    scratch_modes: Mutex<Vec<u32>>,
    scratch: Mutex<Vec<PathBuf>>,
}

fn good_layout(into: &Path, ver: &Version) {
    let f = into.join(folder_name(ver));
    std::fs::create_dir_all(f.join("node_modules")).unwrap();
    std::fs::create_dir_all(f.join("Vitruvian Desktop Relay.app/Contents/MacOS")).unwrap();
    for n in [
        "vrelay",
        "install",
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
    ] {
        std::fs::write(f.join(n), n).unwrap();
    }
}

impl Fake {
    /// A release 0.2.0 on offer, everything in order.
    fn new() -> Fake {
        let ver = v("0.2.0");
        let mut assets = HashMap::new();
        assets.insert(tarball_name(&ver), TARBALL.to_vec());
        assets.insert(
            checksum_name(&ver),
            format!("{}  {}\n", sha256_hex(TARBALL), tarball_name(&ver)).into_bytes(),
        );
        Fake {
            platform: ("macos".into(), "aarch64".into()),
            refs: refs(&["0.1.0", "0.2.0"]),
            assets,
            teams: HashMap::from([
                ("running", Some(RUNNING_TEAM)),
                ("vrelay", Some(RUNNING_TEAM)),
                ("install", Some(RUNNING_TEAM)),
            ]),
            unverified: HashSet::new(),
            banner: "vrelay 0.2.0\n".into(),
            authorities: HashMap::new(),
            enforce_requirement: false,
            arches: HashMap::new(),
            install_error: None,
            unpack_error: None,
            requirements: Mutex::new(vec![]),
            unpack_tops: Mutex::new(vec![]),
            ran_version: Mutex::new(0),
            get_error: None,
            requests: Mutex::new(vec![]),
            download_error: None,
            layout: good_layout,
            urls: Mutex::new(vec![]),
            installs: Mutex::new(vec![]),
            scratch_modes: Mutex::new(vec![]),
            scratch: Mutex::new(vec![]),
        }
    }

    fn urls(&self) -> Vec<String> {
        self.urls.lock().unwrap().clone()
    }

    fn authority(&self, path: &Path) -> String {
        self.authorities
            .get(name_of(path))
            .map(|a| a.to_string())
            .unwrap_or_else(|| "Developer ID Application: Some One (TEAM123456)".to_string())
    }

    fn installed(&self) -> usize {
        self.installs.lock().unwrap().len()
    }
}

fn name_of(p: &Path) -> &'static str {
    match p.file_name().and_then(|n| n.to_str()) {
        Some("vrelay") => "vrelay",
        Some("install") => "install",
        _ => "running",
    }
}

impl Host for Fake {
    fn platform(&self) -> (String, String) {
        self.platform.clone()
    }
    fn git_upload_pack(&self, url: &str, request: &[u8]) -> std::result::Result<Vec<u8>, NetError> {
        self.urls.lock().unwrap().push(url.to_string());
        self.requests.lock().unwrap().push(request.to_vec());
        if let Some(e) = &self.get_error {
            return Err(e.clone());
        }
        Ok(self.refs.clone())
    }
    fn download(&self, url: &str, dest: &Path, max: u64) -> std::result::Result<Fetched, NetError> {
        self.urls.lock().unwrap().push(url.to_string());
        if let Some(e) = &self.download_error {
            return Err(e.clone());
        }
        let asset = url.rsplit('/').next().unwrap();
        match self.assets.get(asset) {
            None => Ok(Fetched::NotFound),
            Some(b) => {
                assert!(b.len() as u64 <= max);
                let parent = dest.parent().unwrap();
                self.scratch.lock().unwrap().push(parent.to_path_buf());
                self.scratch_modes
                    .lock()
                    .unwrap()
                    .push(std::fs::metadata(parent).unwrap().permissions().mode() & 0o777);
                std::fs::write(dest, b).unwrap();
                Ok(Fetched::Saved)
            }
        }
    }
    fn verify_signature(&self, path: &Path, requirement: &str) -> Result<()> {
        self.requirements
            .lock()
            .unwrap()
            .push((name_of(path).to_string(), requirement.to_string()));
        if self.unverified.contains(name_of(path)) {
            Err("a sealed resource is missing or invalid".into())
        } else if self.enforce_requirement
            && !self
                .authority(path)
                .starts_with("Developer ID Application:")
        {
            Err("code failed to satisfy specified code requirement(s)".into())
        } else {
            Ok(())
        }
    }
    fn signing_info(&self, path: &Path) -> Result<SigningInfo> {
        Ok(SigningInfo {
            authority: Some(self.authority(path)),
            team_id: self.teams[name_of(path)].map(str::to_string),
        })
    }
    fn unpack(&self, _tarball: &Path, into: &Path, top: &str) -> Result<()> {
        self.unpack_tops.lock().unwrap().push(top.to_string());
        if let Some(e) = &self.unpack_error {
            return Err(e.clone());
        }
        let ver = v("0.2.0");
        (self.layout)(into, &ver);
        Ok(())
    }
    fn binary_arch(&self, path: &Path) -> Result<String> {
        Ok(self
            .arches
            .get(name_of(path))
            .copied()
            .unwrap_or("arm64")
            .to_string())
    }
    fn staged_version(&self, _vrelay: &Path) -> Result<String> {
        *self.ran_version.lock().unwrap() += 1;
        Ok(self.banner.clone())
    }
    fn install(&self, install: &Path, from: &Path, node: Option<&Path>) -> Result<()> {
        self.installs.lock().unwrap().push((
            install.to_path_buf(),
            from.to_path_buf(),
            node.map(Path::to_path_buf),
        ));
        match &self.install_error {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
    fn running_exe(&self) -> Result<PathBuf> {
        Ok(PathBuf::from("/Users/a/.local/share/vrelay/running"))
    }
}

/// [`crate::update::run`], but a lock that is only briefly held is waited out.
///
/// The update lock is a `flock` on a descriptor, and a descriptor is copied into
/// any child another test forks in the same process until that child execs. For
/// those microseconds the lock looks held by someone else. A test that wants to
/// see "busy" holds the lock itself and calls `crate::update::run`.
fn run(o: &Options, host: &dyn Host, mode: Mode) -> Done {
    for _ in 0..200 {
        let r = crate::update::run(o, host, mode);
        if !matches!(r, Ok(Outcome::Busy)) {
            return r;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    crate::update::run(o, host, mode)
}

fn opts(name: &str) -> (Options, PathBuf) {
    let t = test_dir(name);
    std::fs::create_dir_all(t.join("tmp")).unwrap();
    (
        Options {
            current: v("0.1.0"),
            state_dir: t.join("state"),
            log_dir: t.join("logs"),
            tmp_root: t.join("tmp"),
            source: Source {
                git: "https://git.test".into(),
                download: "https://dl.test".into(),
            },
            node: None,
            env_switch: None,
            now: 1_800_000_000,
            calls_in_flight: 0,
        },
        t,
    )
}

fn refused_with(r: Done, needle: &str) {
    match r {
        Err(Failure::Refused(m)) => assert!(m.contains(needle), "{needle:?} not in {m:?}"),
        other => panic!("expected a refusal naming {needle:?}, got {other:?}"),
    }
}

#[test]
fn updates_when_every_check_passes() {
    let (o, t) = opts("happy");
    let h = Fake::new();
    let r = run(&o, &h, Mode::Update);
    assert_eq!(
        r,
        Ok(Outcome::Updated {
            from: v("0.1.0"),
            to: v("0.2.0")
        })
    );
    // The URLs are built from the parsed version.
    assert_eq!(
        h.urls(),
        [
            "https://git.test/VitruvianSoftware/vitruvian-core.git/git-upload-pack",
            "https://dl.test/VitruvianSoftware/vitruvian-core/releases/download/vitruvian-relay-connector-v0.2.0/vrelay-0.2.0-darwin-arm64.tar.gz.sha256",
            "https://dl.test/VitruvianSoftware/vitruvian-core/releases/download/vitruvian-relay-connector-v0.2.0/vrelay-0.2.0-darwin-arm64.tar.gz",
        ]
    );
    let installs = h.installs.lock().unwrap();
    assert_eq!(installs.len(), 1);
    // The tag list was asked for with one ls-refs for the release prefix.
    assert_eq!(*h.requests.lock().unwrap(), [ls_refs_request()]);
    let (install, from, node) = &installs[0];
    assert!(install.ends_with("vrelay-0.2.0/install"), "{install:?}");
    assert!(from.ends_with("vrelay-0.2.0"), "{from:?}");
    assert_eq!(node, &None);
    // What was downloaded was kept in a private folder, now gone.
    assert_eq!(*h.scratch_modes.lock().unwrap(), [0o700, 0o700]);
    for s in h.scratch.lock().unwrap().iter() {
        assert!(!s.exists(), "{s:?} was left behind");
    }
    assert!(std::fs::read_dir(t.join("tmp")).unwrap().next().is_none());
}

#[test]
fn a_failed_update_leaves_nothing_behind_either() {
    let (o, t) = opts("cleanup");
    let mut h = Fake::new();
    h.install_error = Some("the installer failed: boom".into());
    let r = run(&o, &h, Mode::Update);
    assert_eq!(r, Err(Failure::Failed("the installer failed: boom".into())));
    assert!(std::fs::read_dir(t.join("tmp")).unwrap().next().is_none());
}

#[test]
fn the_installed_node_is_passed_on_only_while_it_exists() {
    let (mut o, t) = opts("node");
    let node = t.join("node");
    std::fs::write(&node, "").unwrap();
    o.node = Some(node.clone());
    let h = Fake::new();
    run(&o, &h, Mode::Update).unwrap();
    assert_eq!(h.installs.lock().unwrap()[0].2, Some(node.clone()));
    std::fs::remove_file(&node).unwrap();
    let h = Fake::new();
    run(&o, &h, Mode::Update).unwrap();
    assert_eq!(h.installs.lock().unwrap()[0].2, None);
}

#[test]
fn the_environment_switch_stops_everything_before_the_network() {
    let (mut o, _t) = opts("env-off");
    for off in ["0", " 0 ", "false", "OFF", "no"] {
        o.env_switch = Some(off.into());
        let h = Fake::new();
        match run(&o, &h, Mode::Update) {
            Ok(Outcome::Off(why)) => assert!(why.contains("VRELAY_AUTO_UPDATE"), "{why}"),
            other => panic!("{off:?}: {other:?}"),
        }
        assert!(h.urls().is_empty(), "{off:?} touched the network");
    }
    // Anything else leaves it on.
    for on in ["1", "", "yes"] {
        o.env_switch = Some(on.into());
        assert_eq!(
            off_reason(&o.state_dir, o.env_switch.as_deref()),
            None,
            "{on:?}"
        );
    }
}

#[test]
fn disable_and_enable_turn_updates_off_and_on() {
    let (o, _t) = opts("marker");
    assert_eq!(off_reason(&o.state_dir, None), None);
    set_enabled(&o.state_dir, false).unwrap();
    let mode = std::fs::metadata(off_marker(&o.state_dir))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    let h = Fake::new();
    match run(&o, &h, Mode::Update) {
        Ok(Outcome::Off(why)) => assert!(why.contains("--enable"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(h.urls().is_empty());
    // A look (`--check`) is not an update: it still answers.
    let h = Fake::new();
    assert!(matches!(
        run(&o, &h, Mode::Check),
        Ok(Outcome::Available { .. })
    ));
    set_enabled(&o.state_dir, true).unwrap();
    assert_eq!(off_reason(&o.state_dir, None), None);
    // Enabling twice is fine.
    set_enabled(&o.state_dir, true).unwrap();
    assert!(matches!(
        run(&o, &Fake::new(), Mode::Update),
        Ok(Outcome::Updated { .. })
    ));
}

#[test]
fn a_mac_that_is_not_apple_silicon_is_refused_before_the_network() {
    for (os, arch) in [
        ("macos", "x86_64"),
        ("linux", "aarch64"),
        ("linux", "x86_64"),
    ] {
        let (o, _t) = opts("arch");
        let mut h = Fake::new();
        h.platform = (os.into(), arch.into());
        refused_with(run(&o, &h, Mode::Update), "Apple silicon");
        assert!(h.urls().is_empty(), "{os}/{arch} touched the network");
        // Looking is refused too: it would offer something that cannot run.
        refused_with(run(&o, &h, Mode::Check), "Apple silicon");
    }
}

#[test]
fn nothing_newer_means_nothing_happens() {
    let (o, _t) = opts("same");
    let mut h = Fake::new();
    h.refs = refs(&["0.0.9", "0.1.0"]);
    assert_eq!(run(&o, &h, Mode::Update), Ok(Outcome::UpToDate(v("0.1.0"))));
    assert_eq!(h.urls().len(), 1, "only the tag list was read");
    assert_eq!(h.installed(), 0);
}

#[test]
fn a_downgrade_is_refused() {
    let (o, _t) = opts("downgrade");
    let mut h = Fake::new();
    h.refs = refs(&["0.0.8", "0.0.9"]);
    refused_with(run(&o, &h, Mode::Update), "not going back");
    assert_eq!(h.urls().len(), 1, "nothing was downloaded");
    assert_eq!(h.installed(), 0);
    // A look reports the same refusal.
    refused_with(run(&o, &h, Mode::Check), "not going back");
}

#[test]
fn a_release_whose_vrelay_is_older_than_its_tag_is_refused() {
    // A correctly signed old build, uploaded under a newer tag.
    for banner in ["vrelay 0.0.9\n", "vrelay 0.1.0\n", "vrelay 0.2.1\n"] {
        let (o, _t) = opts("replay");
        let mut h = Fake::new();
        h.banner = banner.into();
        refused_with(run(&o, &h, Mode::Update), "tagged 0.2.0");
        assert_eq!(h.installed(), 0, "{banner:?} was installed");
    }
    let (o, _t) = opts("replay-garbage");
    let mut h = Fake::new();
    h.banner = "hello\n".into();
    refused_with(run(&o, &h, Mode::Update), "`vrelay version`");
    assert_eq!(h.installed(), 0);
}

#[test]
fn the_newest_version_is_chosen_by_number() {
    let json = refs(&["0.9.0", "0.10.0", "0.2.0"]);
    assert_eq!(newest_tag(&json).unwrap(), Some(v("0.10.0")));
    assert_eq!(newest_tag(b"0000").unwrap(), None);
}

#[test]
fn tags_that_are_not_plain_semver_are_never_chosen() {
    let json = refs(&["0.3.0", "0.4.0-rc.1", "next", "0.4", "01.0.0", "0.3.0+7"]);
    assert_eq!(newest_tag(&json).unwrap(), Some(v("0.3.0")));
    // Only such tags: refused, naming them.
    let json = refs(&["0.4.0-rc.1", "next"]);
    let err = newest_tag(&json).unwrap_err();
    assert!(
        err.contains("0.4.0-rc.1") && err.contains("MAJOR.MINOR.PATCH"),
        "{err}"
    );
    let (o, _t) = opts("bad-tags");
    let mut h = Fake::new();
    h.refs = json;
    refused_with(run(&o, &h, Mode::Update), "will not install");
    assert_eq!(h.urls().len(), 1);
    // Garbage is not trusted either.
    assert!(newest_tag(b"not a ref list").is_err());
    assert!(newest_tag(br#"[{"ref":"refs/tags/vitruvian-relay-connector-v9.0.0"}]"#).is_err());
}

#[test]
fn the_ls_refs_request_asks_for_the_release_tags_only() {
    assert_eq!(
        ls_refs_request(),
        b"0014command=ls-refs\n0001\
          0035ref-prefix refs/tags/vitruvian-relay-connector-v\n0000"
            .to_vec()
    );
    assert_eq!(pkt_line(b"a\n"), b"0006a\n");
}

#[test]
fn an_ls_refs_answer_is_read_strictly() {
    let good = answer(&["refs/tags/a", "refs/tags/b"]);
    assert_eq!(
        parse_ls_refs(&good).unwrap(),
        ["refs/tags/a", "refs/tags/b"]
    );
    // Attributes after the name (`peeled:`, `symref-target:`) are ignored; a
    // SHA-256 repository's 64-digit ids are taken; the newline is optional.
    let mut odd =
        pkt_line(format!("{} refs/tags/a peeled:{}\n", "b".repeat(40), "c".repeat(40)).as_bytes());
    odd.extend(pkt_line(
        format!("{} refs/tags/b", "d".repeat(64)).as_bytes(),
    ));
    odd.extend(b"0000");
    assert_eq!(parse_ls_refs(&odd).unwrap(), ["refs/tags/a", "refs/tags/b"]);
    assert_eq!(parse_ls_refs(b"0000").unwrap(), Vec::<String>::new());
    // The length's hex digits may be either case.
    let upper = format!(
        "005A{} refs/tags/vitruvian-relay-connector-v10.11.4\n0000",
        "f".repeat(40)
    );
    assert_eq!(upper.len(), 0x5a + 4);
    assert_eq!(
        parse_ls_refs(upper.as_bytes()).unwrap(),
        ["refs/tags/vitruvian-relay-connector-v10.11.4"]
    );

    let err_line = [
        pkt_line(b"ERR upload-pack: not our ref\n"),
        b"0000".to_vec(),
    ]
    .concat();
    for (bad, needle) in [
        (b"".to_vec(), "ends before"),
        (good[..good.len() - 4].to_vec(), "ends before"),
        (good[..10].to_vec(), "runs past the end"),
        (
            [good.clone(), b"junk".to_vec()].concat(),
            "more after its end",
        ),
        (b"<!DOCTYPE html><html>".to_vec(), "<!DOCTYPE"),
        (err_line, "not our ref"),
        ([b"0001".to_vec(), good.clone()].concat(), "special line"),
        ([b"0002".to_vec(), good.clone()].concat(), "special line"),
        ([b"0003".to_vec(), good.clone()].concat(), "special line"),
        // An empty line (length 4, no payload) names nothing.
        ([b"0004".to_vec(), good.clone()].concat(), "object id"),
        (
            [pkt_line(b"zz refs/tags/a\n"), b"0000".to_vec()].concat(),
            "object id",
        ),
        (
            [
                pkt_line(format!("{}\n", "e".repeat(40)).as_bytes()),
                b"0000".to_vec(),
            ]
            .concat(),
            "names no ref",
        ),
    ] {
        let e = parse_ls_refs(&bad).unwrap_err();
        assert!(e.contains(needle), "{needle:?} not in {e:?}");
    }
}

#[test]
fn a_tag_of_another_product_is_not_a_vrelay_release() {
    // The prefix is asked for, but what comes back is filtered again.
    let refs = answer(&[
        "refs/tags/vitruvian-speaker-v9.0.0",
        "refs/heads/vitruvian-relay-connector-v9.0.0",
        "refs/tags/vitruvian-relay-connector-v0.2.0",
    ]);
    assert_eq!(newest_tag(&refs).unwrap(), Some(v("0.2.0")));
    let only_others = answer(&["refs/tags/vitruvian-speaker-v9.0.0"]);
    assert_eq!(newest_tag(&only_others).unwrap(), None);
}

#[test]
fn no_release_yet_is_not_an_error() {
    let (o, _t) = opts("none");
    let mut h = Fake::new();
    h.refs = b"0000".to_vec();
    assert_eq!(run(&o, &h, Mode::Update), Ok(Outcome::NoRelease));
}

#[test]
fn check_says_what_is_available_and_downloads_nothing() {
    let (o, _t) = opts("check");
    let h = Fake::new();
    assert_eq!(
        run(&o, &h, Mode::Check),
        Ok(Outcome::Available {
            current: v("0.1.0"),
            latest: v("0.2.0")
        })
    );
    assert_eq!(h.urls().len(), 1);
    assert_eq!(h.installed(), 0);
}

#[test]
fn a_checksum_mismatch_is_refused() {
    let (o, _t) = opts("sum-bad");
    let mut h = Fake::new();
    h.assets.insert(
        "vrelay-0.2.0-darwin-arm64.tar.gz".into(),
        b"a different file".to_vec(),
    );
    refused_with(run(&o, &h, Mode::Update), "does not match its checksum");
    assert_eq!(h.installed(), 0);
}

#[test]
fn a_checksum_file_for_another_file_or_in_another_shape_is_refused() {
    for body in [
        format!("{}  other.tar.gz\n", sha256_hex(TARBALL)),
        "not a hash  vrelay-0.2.0-darwin-arm64.tar.gz\n".to_string(),
        String::new(),
        format!(
            "{}  vrelay-0.2.0-darwin-arm64.tar.gz extra\n",
            sha256_hex(TARBALL)
        ),
    ] {
        let (o, _t) = opts("sum-shape");
        let mut h = Fake::new();
        h.assets.insert(
            "vrelay-0.2.0-darwin-arm64.tar.gz.sha256".into(),
            body.clone().into_bytes(),
        );
        match run(&o, &h, Mode::Update) {
            Err(Failure::Refused(_)) => {}
            other => panic!("{body:?}: {other:?}"),
        }
        assert_eq!(h.installed(), 0, "{body:?}");
    }
}

#[test]
fn checksum_files_may_leave_the_name_out_or_mark_binary_mode() {
    let t = sha256_hex(TARBALL);
    let asset = "vrelay-0.2.0-darwin-arm64.tar.gz";
    assert_eq!(parse_checksum(&format!("{t}\n"), asset).unwrap(), t);
    assert_eq!(
        parse_checksum(&format!("{t} *{asset}\n"), asset).unwrap(),
        t
    );
    assert_eq!(
        parse_checksum(&format!("{t}  ./{asset}\n"), asset).unwrap(),
        t
    );
    assert_eq!(
        parse_checksum(&format!("{}  {asset}\n", t.to_uppercase()), asset).unwrap(),
        t
    );
}

#[test]
fn sha256_is_right() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let t = test_dir("sha-file");
    std::fs::create_dir_all(&t).unwrap();
    std::fs::write(t.join("f"), b"abc").unwrap();
    assert_eq!(sha256_file(&t.join("f")).unwrap(), sha256_hex(b"abc"));
}

#[test]
fn a_binary_signed_by_another_team_is_refused() {
    for which in ["vrelay", "install"] {
        let (o, _t) = opts("team");
        let mut h = Fake::new();
        h.teams.insert(which, Some("EVIL999999"));
        let r = run(&o, &h, Mode::Update);
        refused_with(r, "EVIL999999");
        assert_eq!(h.installed(), 0, "{which}");
    }
}

#[test]
fn a_binary_with_no_team_is_refused() {
    for which in ["vrelay", "install"] {
        let (o, _t) = opts("no-team");
        let mut h = Fake::new();
        h.teams.insert(which, None);
        refused_with(run(&o, &h, Mode::Update), "no Team ID");
        assert_eq!(h.installed(), 0, "{which}");
    }
}

#[test]
fn an_unsigned_running_vrelay_updates_nothing() {
    let (o, _t) = opts("running-unsigned");
    let mut h = Fake::new();
    h.teams.insert("running", None);
    refused_with(run(&o, &h, Mode::Update), "not signed with a Developer ID");
    assert_eq!(h.urls().len(), 1, "nothing was downloaded");
    assert_eq!(h.installed(), 0);
}

#[test]
fn a_binary_that_fails_codesign_verify_is_refused() {
    for which in ["vrelay", "install"] {
        let (o, _t) = opts("verify");
        let mut h = Fake::new();
        h.unverified.insert(which);
        refused_with(
            run(&o, &h, Mode::Update),
            &format!("{which} in the release is not a validly signed"),
        );
        assert_eq!(h.installed(), 0, "{which}");
    }
}

#[test]
fn a_tarball_that_is_not_one_release_folder_is_refused() {
    fn extra_entry(into: &Path, ver: &Version) {
        good_layout(into, ver);
        std::fs::write(into.join("evil"), "x").unwrap();
    }
    fn wrong_folder(into: &Path, _ver: &Version) {
        good_layout(into, &Version::parse("0.1.9").unwrap());
    }
    fn linked_binary(into: &Path, ver: &Version) {
        good_layout(into, ver);
        let f = into.join(folder_name(ver));
        std::fs::remove_file(f.join("vrelay")).unwrap();
        std::os::unix::fs::symlink("/bin/sh", f.join("vrelay")).unwrap();
    }
    fn no_modules(into: &Path, ver: &Version) {
        good_layout(into, ver);
        std::fs::remove_dir_all(into.join(folder_name(ver)).join("node_modules")).unwrap();
    }
    fn no_update_plist(into: &Path, ver: &Version) {
        good_layout(into, ver);
        std::fs::remove_file(
            into.join(folder_name(ver))
                .join("com.vitruvian.vrelay.update.plist"),
        )
        .unwrap();
    }
    fn nothing(_: &Path, _: &Version) {}
    for layout in [
        extra_entry as fn(&Path, &Version),
        wrong_folder,
        linked_binary,
        no_modules,
        no_update_plist,
        nothing,
    ] {
        let (o, _t) = opts("layout");
        let mut h = Fake::new();
        h.layout = layout;
        match run(&o, &h, Mode::Update) {
            Err(Failure::Refused(_)) => {}
            other => panic!("{other:?}"),
        }
        assert_eq!(h.installed(), 0);
    }
}

#[test]
fn a_release_without_files_is_not_an_error_yet() {
    let (o, _t) = opts("not-published");
    let mut h = Fake::new();
    h.assets.clear();
    assert_eq!(
        run(&o, &h, Mode::Update),
        Ok(Outcome::NotPublished(v("0.2.0")))
    );
    // Only the checksum there is as good as nothing.
    let mut h = Fake::new();
    h.assets.remove("vrelay-0.2.0-darwin-arm64.tar.gz");
    assert_eq!(
        run(&o, &h, Mode::Update),
        Ok(Outcome::NotPublished(v("0.2.0")))
    );
    assert_eq!(h.installed(), 0);
}

#[test]
fn a_rate_limit_or_no_network_is_try_later_not_an_error() {
    // Asking for the tag list, and downloading: rate limited with either
    // status, or GitHub not reachable at all.
    for (which, code) in [
        ("get", "403"),
        ("get", "429"),
        ("get", "unreachable"),
        ("download", "403"),
        ("download", "429"),
        ("download", "unreachable"),
    ] {
        let (o, t) = opts("rate-limit");
        let mut h = Fake::new();
        let limited = if code == "unreachable" {
            NetError::Unreachable("cannot reach GitHub (unreachable)".into())
        } else {
            NetError::RateLimited(format!("HTTP {code}"))
        };
        if which == "get" {
            h.get_error = Some(limited);
        } else {
            h.download_error = Some(limited);
        }
        let r = run(&o, &h, Mode::Update);
        match &r {
            Ok(Outcome::TryLater(why)) => assert!(why.contains(code), "{why}"),
            other => panic!("{which} {code}: {other:?}"),
        }
        assert_eq!(h.installed(), 0);
        // One calm line, and the run counts as a success (exit 0).
        let line = describe(&r);
        assert!(
            line.starts_with("skipped:") && line.contains("try again later"),
            "{line}"
        );
        assert!(
            !line.contains("failed") && !line.contains("refused"),
            "{line}"
        );
        // Nothing is left behind.
        assert!(std::fs::read_dir(t.join("tmp")).unwrap().next().is_none());
    }
    // Any other network failure (GitHub answering 500, say) is still a failure.
    let (o, _t) = opts("net-failure");
    let mut h = Fake::new();
    h.get_error = Some(NetError::Failed("GitHub answered 500".into()));
    assert_eq!(
        run(&o, &h, Mode::Update),
        Err(Failure::Failed("GitHub answered 500".into()))
    );
}

#[test]
fn a_second_update_does_not_start_while_one_runs() {
    let (o, _t) = opts("busy");
    let held = update_lock(&o.state_dir).unwrap().unwrap();
    let h = Fake::new();
    assert_eq!(crate::update::run(&o, &h, Mode::Update), Ok(Outcome::Busy));
    assert!(h.urls().is_empty());
    // A look needs no lock.
    assert!(matches!(
        run(&o, &Fake::new(), Mode::Check),
        Ok(Outcome::Available { .. })
    ));
    drop(held);
    assert!(matches!(
        run(&o, &Fake::new(), Mode::Update),
        Ok(Outcome::Updated { .. })
    ));
}

#[test]
fn an_installer_failure_is_reported_as_a_failure() {
    let (o, _t) = opts("install-fails");
    let mut h = Fake::new();
    h.install_error = Some("the installer failed: no Developer ID".into());
    match run(&o, &h, Mode::Update) {
        Err(Failure::Failed(m)) => assert!(m.contains("the installer failed"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn codesign_details_are_read_from_dvv_output() {
    let text =
        "Executable=/x/vrelay\nIdentifier=dev.vitruvian.vrelay\nFormat=Mach-O thin (arm64)\n\
                Authority=Developer ID Application: Some One (TEAM123456)\n\
                Authority=Developer ID Certification Authority\nAuthority=Apple Root CA\n\
                TeamIdentifier=TEAM123456\n";
    let info = parse_signing_info(text);
    assert_eq!(info.team_id.as_deref(), Some("TEAM123456"));
    assert!(info.developer_id());
    assert_eq!(
        info.authority.as_deref(),
        Some("Developer ID Application: Some One (TEAM123456)")
    );
    // Ad hoc: no team, no authority.
    let adhoc = parse_signing_info("Signature=adhoc\nTeamIdentifier=not set\n");
    assert_eq!(adhoc, SigningInfo::default());
    assert!(!adhoc.developer_id());
    // Signed, but by a development certificate.
    let dev = parse_signing_info(
        "Authority=Apple Development: Some One (AAAAAAAAAA)\nTeamIdentifier=AAAAAAAAAA\n",
    );
    assert!(!dev.developer_id());
}

#[test]
fn utc_stamps() {
    assert_eq!(utc_stamp(0), "1970-01-01T00:00:00Z");
    assert_eq!(utc_stamp(951_868_800), "2000-03-01T00:00:00Z");
    assert_eq!(utc_stamp(1_709_251_199), "2024-02-29T23:59:59Z");
    assert_eq!(utc_stamp(1_796_378_400), "2026-12-04T10:00:00Z");
}

#[test]
fn each_attempt_is_one_line_in_update_log() {
    let (o, _t) = opts("log");
    let cur = v("0.1.0");
    let r = run(&o, &Fake::new(), Mode::Update);
    append_log(&o.log_dir, 1_796_378_400, &cur, &describe(&r)).unwrap();
    let mut bad = Fake::new();
    bad.banner = "vrelay 0.0.1\nsneaky second line".into();
    let r = run(&o, &bad, Mode::Update);
    append_log(&o.log_dir, 1_796_378_401, &cur, &describe(&r)).unwrap();
    let text = std::fs::read_to_string(log_path(&o.log_dir)).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert_eq!(
        lines[0],
        "2026-12-04T10:00:00Z vrelay 0.1.0: updated 0.1.0 -> 0.2.0"
    );
    assert!(
        lines[1].starts_with("2026-12-04T10:00:01Z vrelay 0.1.0: refused:"),
        "{}",
        lines[1]
    );
    let mode = std::fs::metadata(log_path(&o.log_dir))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    let dir_mode = std::fs::metadata(&o.log_dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700);
}

#[test]
fn a_message_with_a_newline_is_still_one_line() {
    let (o, _t) = opts("log-newline");
    append_log(&o.log_dir, 0, &v("0.1.0"), "failed: a\nb\r\nc").unwrap();
    let text = std::fs::read_to_string(log_path(&o.log_dir)).unwrap();
    assert_eq!(text.lines().count(), 1, "{text:?}");
}

#[test]
fn update_log_rotates_past_its_cap() {
    let (o, _t) = opts("log-rotate");
    std::fs::create_dir_all(&o.log_dir).unwrap();
    std::fs::write(log_path(&o.log_dir), vec![b'x'; LOG_MAX_BYTES as usize + 1]).unwrap();
    append_log(&o.log_dir, 0, &v("0.1.0"), "up to date").unwrap();
    assert!(o.log_dir.join("update.log.1").is_file());
    let text = std::fs::read_to_string(log_path(&o.log_dir)).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");
}

#[test]
fn every_outcome_says_something() {
    let a = v("0.1.0");
    let b = v("0.2.0");
    for (r, want) in [
        (Ok(Outcome::UpToDate(a)), "up to date at 0.1.0"),
        (Ok(Outcome::NoRelease), "no release"),
        (Ok(Outcome::Busy), "another vrelay update"),
        (Ok(Outcome::NotPublished(b)), "0.2.0 has no files"),
        (
            Ok(Outcome::Off("because".into())),
            "skipped: auto-update is off: because",
        ),
        (
            Ok(Outcome::Available {
                current: a,
                latest: b,
            }),
            "0.1.0 -> 0.2.0",
        ),
        (Err(Failure::Failed("x".into())), "failed: x"),
        (
            Ok(Outcome::TryLater("cannot reach GitHub".into())),
            "skipped: cannot reach GitHub; will try again later",
        ),
    ] {
        assert!(describe(&r).contains(want), "{r:?}: {}", describe(&r));
    }
}

#[test]
fn the_installed_node_comes_from_bridge_json() {
    let t = test_dir("bridge-node");
    let share = t.join(".local/share/vrelay");
    std::fs::create_dir_all(&share).unwrap();
    let node = t.join("node");
    std::fs::write(&node, "").unwrap();
    std::fs::write(
        share.join("bridge.json"),
        format!(r#"{{"node":"{}","entry":"/x"}}"#, node.display()),
    )
    .unwrap();
    assert_eq!(installed_node(&t), Some(node.clone()));
    std::fs::remove_file(&node).unwrap();
    assert_eq!(installed_node(&t), None);
    assert_eq!(installed_node(&t.join("nowhere")), None);
}

// ---- The signer must be a Developer ID Application of the same team ---------

#[test]
fn the_requirement_names_the_team_and_the_developer_id_application_certificate() {
    let r = developer_id_requirement("TEAM123456").unwrap();
    assert_eq!(
        r,
        "anchor apple generic and certificate leaf[subject.OU] = \"TEAM123456\" \
         and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
         and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
    );
    // Only a Team ID goes in: nothing that could change the requirement.
    for bad in [
        "",
        "team123456",
        "TEAM12345",
        "TEAM1234567",
        "TEAM12345\"",
        "AAAAAAAAAA or true",
        "AAAAAAAAA\n",
    ] {
        assert!(developer_id_requirement(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn both_binaries_are_verified_against_the_developer_id_requirement_of_the_running_team() {
    let (o, _t) = opts("requirement");
    let h = Fake::new();
    run(&o, &h, Mode::Update).unwrap();
    let want = developer_id_requirement(RUNNING_TEAM).unwrap();
    let got = h.requirements.lock().unwrap().clone();
    assert_eq!(
        got,
        [
            ("vrelay".to_string(), want.clone()),
            ("install".to_string(), want)
        ]
    );
}

#[test]
fn a_staged_binary_signed_with_an_apple_development_certificate_is_refused() {
    // Same team, validly signed, but not a Developer ID: refused by what the
    // host's codesign enforces (-R) and, if that were missing, by the
    // authority read back.
    for which in ["vrelay", "install"] {
        for enforce in [true, false] {
            let (o, _t) = opts("apple-development");
            let mut h = Fake::new();
            h.authorities
                .insert(which, "Apple Development: Some One (TEAM123456)");
            h.enforce_requirement = enforce;
            let r = run(&o, &h, Mode::Update);
            refused_with(
                r,
                if enforce {
                    "not a validly signed Developer ID Application"
                } else {
                    "not signed with a Developer ID Application certificate"
                },
            );
            assert_eq!(h.installed(), 0, "{which} {enforce}");
            assert_eq!(
                *h.ran_version.lock().unwrap(),
                0,
                "it was run: {which} {enforce}"
            );
        }
    }
    // Other certificate kinds of the same team too.
    for authority in [
        "Mac Developer: Some One (TEAM123456)",
        "3rd Party Mac Developer Application: Some One (TEAM123456)",
        "Apple Distribution: Some One (TEAM123456)",
    ] {
        let (o, _t) = opts("apple-other");
        let mut h = Fake::new();
        h.authorities.insert("vrelay", authority);
        refused_with(run(&o, &h, Mode::Update), "Developer ID Application");
        assert_eq!(h.installed(), 0, "{authority}");
    }
}

#[test]
fn a_running_vrelay_that_is_not_a_developer_id_updates_nothing() {
    let (o, _t) = opts("running-apple-dev");
    let mut h = Fake::new();
    h.authorities
        .insert("running", "Apple Development: Some One (TEAM123456)");
    refused_with(
        run(&o, &h, Mode::Update),
        "not with a Developer ID Application certificate",
    );
    assert_eq!(h.urls().len(), 1, "nothing was downloaded");
    assert_eq!(h.installed(), 0);
}

// ---- The staged binaries are built for this CPU -----------------------------

#[test]
fn a_binary_for_another_cpu_is_refused_before_it_is_run() {
    for (which, arch) in [
        ("vrelay", "x86_64"),
        ("install", "x86_64"),
        ("vrelay", "universal"),
        ("install", "unknown"),
    ] {
        let (o, _t) = opts("arch-binary");
        let mut h = Fake::new();
        h.arches.insert(which, arch);
        refused_with(
            run(&o, &h, Mode::Update),
            &format!("{which} in the release is built for {arch}"),
        );
        assert_eq!(*h.ran_version.lock().unwrap(), 0, "{which} {arch} was run");
        assert_eq!(h.installed(), 0);
    }
}

#[test]
fn the_cpu_is_read_from_the_mach_o_header() {
    let h = |bytes: [u8; 8]| macho_arch(&bytes);
    assert_eq!(h([0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0x00, 0x00, 0x01]), "arm64");
    assert_eq!(
        h([0xcf, 0xfa, 0xed, 0xfe, 0x07, 0x00, 0x00, 0x01]),
        "x86_64"
    );
    assert_eq!(
        h([0xcf, 0xfa, 0xed, 0xfe, 0x12, 0x00, 0x00, 0x01]),
        "unknown"
    );
    assert_eq!(h([0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2]), "universal");
    assert_eq!(h(*b"#!/bin/s"), "unknown");
    assert_eq!(h([0x7f, b'E', b'L', b'F', 2, 1, 1, 0]), "unknown");
    // On a real file, through the real host.
    let t = test_dir("macho");
    std::fs::create_dir_all(&t).unwrap();
    std::fs::write(t.join("arm"), [0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 1, 9, 9]).unwrap();
    std::fs::write(t.join("short"), [0xcf]).unwrap();
    let host = SystemHost::new();
    assert_eq!(host.binary_arch(&t.join("arm")).unwrap(), "arm64");
    assert!(host.binary_arch(&t.join("short")).is_err());
    assert!(host.binary_arch(&t.join("missing")).is_err());
}

// ---- The tarball is read before it is unpacked ---------------------------------

#[test]
fn the_tarball_is_unpacked_only_into_the_folder_the_release_is_named_for() {
    let (o, _t) = opts("unpack-top");
    let h = Fake::new();
    run(&o, &h, Mode::Update).unwrap();
    assert_eq!(*h.unpack_tops.lock().unwrap(), ["vrelay-0.2.0"]);
}

#[test]
fn a_tarball_the_reader_refuses_is_a_refusal_and_nothing_is_installed() {
    let (o, _t) = opts("unpack-refused");
    let mut h = Fake::new();
    h.unpack_error = Some("the tarball has an absolute path: /etc/x".into());
    refused_with(
        run(&o, &h, Mode::Update),
        "was not unpacked: the tarball has an absolute path",
    );
    assert_eq!(h.installed(), 0);
}

// ---- A call in progress puts an update off -----------------------------------

#[test]
fn an_update_waits_for_a_call_to_end_and_goes_ahead_after_a_day() {
    let (mut o, _t) = opts("defer");
    o.calls_in_flight = 2;
    let h = Fake::new();
    let r = run(&o, &h, Mode::Update);
    assert_eq!(
        r,
        Ok(Outcome::Deferred {
            calls: 2,
            since: o.now
        })
    );
    assert_eq!(h.urls().len(), 1, "nothing was downloaded");
    assert_eq!(h.installed(), 0);
    let line = describe(&r);
    assert!(
        line.starts_with("deferred:") && line.contains("2 call(s)"),
        "{line}"
    );
    // The next run, an hour on and still busy: still waiting, since the same time.
    let first = o.now;
    o.now += 3600;
    let r = run(&o, &Fake::new(), Mode::Update);
    assert_eq!(
        r,
        Ok(Outcome::Deferred {
            calls: 2,
            since: first
        })
    );
    // Just short of a day: still waiting.
    o.now = first + MAX_DEFER_SECS - 1;
    assert!(matches!(
        run(&o, &Fake::new(), Mode::Update),
        Ok(Outcome::Deferred { .. })
    ));
    // A day: it goes ahead anyway, and forgets it was waiting.
    o.now = first + MAX_DEFER_SECS;
    let h = Fake::new();
    assert!(matches!(
        run(&o, &h, Mode::Update),
        Ok(Outcome::Updated { .. })
    ));
    assert_eq!(h.installed(), 1);
    assert!(!o.state_dir.join(DEFER_MARKER).exists());
}

#[test]
fn a_quiet_moment_clears_the_wait_and_updates() {
    let (mut o, _t) = opts("defer-quiet");
    o.calls_in_flight = 1;
    assert!(matches!(
        run(&o, &Fake::new(), Mode::Update),
        Ok(Outcome::Deferred { .. })
    ));
    assert!(o.state_dir.join(DEFER_MARKER).exists());
    o.calls_in_flight = 0;
    o.now += 60;
    let h = Fake::new();
    assert!(matches!(
        run(&o, &h, Mode::Update),
        Ok(Outcome::Updated { .. })
    ));
    assert!(!o.state_dir.join(DEFER_MARKER).exists());
    // And the next busy spell starts a new wait, not the old one.
    o.calls_in_flight = 1;
    o.now += 10 * 3600;
    assert_eq!(
        run(&o, &Fake::new(), Mode::Update),
        Ok(Outcome::Deferred {
            calls: 1,
            since: o.now
        })
    );
}

#[test]
fn a_failure_after_the_cap_does_not_start_a_new_wait() {
    // Busy for a day: it goes ahead, and GitHub says 429. The next run, still
    // busy, must not wait another day: the wait began a day and a bit ago.
    let (mut o, _t) = opts("defer-then-fail");
    o.calls_in_flight = 1;
    let first = o.now;
    assert!(matches!(
        run(&o, &Fake::new(), Mode::Update),
        Ok(Outcome::Deferred { .. })
    ));
    for (name, fail) in [
        (
            "rate limited",
            Some(NetError::RateLimited("HTTP 429".into())),
        ),
        ("network", Some(NetError::Failed("cannot reach".into()))),
    ] {
        o.now = first + MAX_DEFER_SECS + 60;
        let mut h = Fake::new();
        h.download_error = fail;
        let r = run(&o, &h, Mode::Update);
        assert!(!matches!(r, Ok(Outcome::Deferred { .. })), "{name}: {r:?}");
        assert!(
            o.state_dir.join(DEFER_MARKER).exists(),
            "{name}: the marker went"
        );
        // The next run, still busy: past the cap, so it goes ahead.
        o.now += 6 * 3600;
        let h = Fake::new();
        let r = run(&o, &h, Mode::Update);
        assert!(matches!(r, Ok(Outcome::Updated { .. })), "{name}: {r:?}");
        assert_eq!(h.installed(), 1);
        // (A later busy spell starts a new wait, as the update went in.)
        assert!(!o.state_dir.join(DEFER_MARKER).exists());
        o.now += 3600;
        assert!(matches!(
            run(&o, &Fake::new(), Mode::Update),
            Ok(Outcome::Deferred { .. })
        ));
        // Reset for the next case.
        let _ = std::fs::remove_file(o.state_dir.join(DEFER_MARKER));
        o.now = first;
        assert!(matches!(
            run(&o, &Fake::new(), Mode::Update),
            Ok(Outcome::Deferred { .. })
        ));
    }
    // The tarball missing (the release not published yet) is transient too.
    o.now = first + MAX_DEFER_SECS + 60;
    let mut h = Fake::new();
    h.assets.clear();
    assert!(matches!(
        run(&o, &h, Mode::Update),
        Ok(Outcome::NotPublished(_))
    ));
    assert!(o.state_dir.join(DEFER_MARKER).exists());
    o.now += 3600;
    assert!(matches!(
        run(&o, &Fake::new(), Mode::Update),
        Ok(Outcome::Updated { .. })
    ));
}

#[test]
fn an_update_that_is_refused_keeps_its_place_in_the_wait_too() {
    let (mut o, _t) = opts("defer-then-refused");
    o.calls_in_flight = 1;
    let first = o.now;
    run(&o, &Fake::new(), Mode::Update).unwrap();
    o.now = first + MAX_DEFER_SECS;
    let mut h = Fake::new();
    h.banner = "vrelay 0.0.1\n".into();
    assert!(run(&o, &h, Mode::Update).is_err());
    assert!(o.state_dir.join(DEFER_MARKER).exists());
}

#[test]
fn catching_up_by_another_route_ends_the_wait() {
    let (mut o, _t) = opts("defer-caught-up");
    o.calls_in_flight = 1;
    run(&o, &Fake::new(), Mode::Update).unwrap();
    assert!(o.state_dir.join(DEFER_MARKER).exists());
    // Someone installed 0.2.0 by hand: this vrelay is the newest.
    o.current = v("0.2.0");
    assert_eq!(
        run(&o, &Fake::new(), Mode::Update),
        Ok(Outcome::UpToDate(v("0.2.0")))
    );
    assert!(!o.state_dir.join(DEFER_MARKER).exists());
    // A look does not touch it.
    o.current = v("0.1.0");
    run(&o, &Fake::new(), Mode::Update).unwrap();
    o.current = v("0.2.0");
    run(&o, &Fake::new(), Mode::Check).unwrap();
    assert!(o.state_dir.join(DEFER_MARKER).exists());
}

#[test]
fn a_look_and_an_up_to_date_vrelay_are_not_put_off() {
    let (mut o, _t) = opts("defer-check");
    o.calls_in_flight = 3;
    assert!(matches!(
        run(&o, &Fake::new(), Mode::Check),
        Ok(Outcome::Available { .. })
    ));
    assert!(!o.state_dir.join(DEFER_MARKER).exists());
    let mut h = Fake::new();
    h.refs = refs(&["0.1.0"]);
    assert_eq!(run(&o, &h, Mode::Update), Ok(Outcome::UpToDate(v("0.1.0"))));
}

#[test]
fn a_garbled_wait_marker_starts_a_new_wait() {
    for body in ["", "tomorrow", "99999999999999"] {
        let (mut o, _t) = opts("defer-garbled");
        o.calls_in_flight = 1;
        std::fs::create_dir_all(&o.state_dir).unwrap();
        std::fs::write(o.state_dir.join(DEFER_MARKER), body).unwrap();
        assert_eq!(
            run(&o, &Fake::new(), Mode::Update),
            Ok(Outcome::Deferred {
                calls: 1,
                since: o.now
            }),
            "{body:?}"
        );
    }
}

// ---- The real host, against a local server and real tools ----------------

mod real {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Every request a [`serve`] server was sent, whole (head and body).
    type Seen = std::sync::Arc<Mutex<Vec<Vec<u8>>>>;

    /// Serves `routes` (path -> status and body) on 127.0.0.1 until the
    /// test ends. Returns the base URL.
    fn serve(routes: Vec<(&'static str, u16, Vec<u8>)>) -> String {
        serve_seen(routes).0
    }

    /// One whole request: the head, then as much body as it says it has.
    fn read_request(s: &mut std::net::TcpStream) -> Vec<u8> {
        let mut req = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = s.read(&mut buf).unwrap_or(0);
            if n == 0 {
                return req;
            }
            req.extend_from_slice(&buf[..n]);
            let Some(end) = req.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&req[..end]).to_ascii_lowercase();
            let body_len = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|n| n.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if req.len() >= end + 4 + body_len {
                return req;
            }
        }
    }

    /// [`serve`], also keeping every request it was sent.
    fn serve_seen(routes: Vec<(&'static str, u16, Vec<u8>)>) -> (String, Seen) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen: Seen = Default::default();
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                let raw = read_request(&mut s);
                log.lock().unwrap().push(raw.clone());
                let req = String::from_utf8_lossy(&raw).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                let (status, body) = routes
                    .iter()
                    .find(|(p, _, _)| *p == path)
                    .map(|(_, c, b)| (*c, b.clone()))
                    .unwrap_or((404, b"{}".to_vec()));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            }
        });
        (base, seen)
    }

    /// Where a real run sends its ls-refs, on a [`serve`] server.
    fn upload_pack_path() -> &'static str {
        Box::leak(format!("/{REPO}.git/git-upload-pack").into_boxed_str())
    }

    /// The same place for both, as on GitHub.
    fn source(base: &str) -> Source {
        Source {
            git: base.to_string(),
            download: base.to_string(),
        }
    }

    #[test]
    fn ls_refs_download_and_the_size_limit() {
        let (base, seen) = serve_seen(vec![
            ("/r.git/git-upload-pack", 200, b"0000".to_vec()),
            ("/file", 200, b"0123456789".to_vec()),
            ("/limited", 429, b"Too many requests".to_vec()),
            ("/huge", 200, vec![b'0'; 1024 * 1024 + 1]),
        ]);
        let host = SystemHost::new();
        let url = format!("{base}/r.git/git-upload-pack");
        assert_eq!(
            host.git_upload_pack(&url, &ls_refs_request()).unwrap(),
            b"0000"
        );
        // A git protocol v2 POST: its content type, v2 asked for, and the
        // request as the body.
        let req = seen.lock().unwrap()[0].clone();
        let end = req.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&req[..end]).to_ascii_lowercase();
        assert!(head.starts_with("post /r.git/git-upload-pack "), "{head}");
        for h in [
            "content-type: application/x-git-upload-pack-request",
            "accept: application/x-git-upload-pack-result",
            "git-protocol: version=2",
        ] {
            assert!(head.lines().any(|l| l == h), "{h:?} not in {head}");
        }
        assert_eq!(&req[end + 4..], ls_refs_request().as_slice());
        match host
            .git_upload_pack(&format!("{base}/limited"), b"")
            .unwrap_err()
        {
            NetError::RateLimited(m) => {
                assert!(m.contains("429") && m.contains("Too many requests"), "{m}")
            }
            other => panic!("{other:?}"),
        }
        // An answer past the cap is refused, not read on and on.
        assert!(matches!(
            host.git_upload_pack(&format!("{base}/huge"), b""),
            Err(NetError::Failed(m)) if m.contains("more than")
        ));
        // Nothing listening: unreachable, which is "try later".
        assert!(matches!(
            host.git_upload_pack("http://127.0.0.1:1/r.git/git-upload-pack", b""),
            Err(NetError::Unreachable(m)) if m.contains("cannot reach GitHub")
        ));

        let t = test_dir("real-download");
        std::fs::create_dir_all(&t).unwrap();
        assert_eq!(
            host.download(&format!("{base}/file"), &t.join("a"), 10)
                .unwrap(),
            Fetched::Saved
        );
        assert_eq!(std::fs::read(t.join("a")).unwrap(), b"0123456789");
        let mode = std::fs::metadata(t.join("a")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        // One byte over the limit is refused.
        let err = host
            .download(&format!("{base}/file"), &t.join("b"), 9)
            .unwrap_err();
        assert!(
            matches!(&err, NetError::Failed(m) if m.contains("larger than")),
            "{err:?}"
        );
        // A 404 is "not there", not an error.
        assert_eq!(
            host.download(&format!("{base}/missing"), &t.join("c"), 10)
                .unwrap(),
            Fetched::NotFound
        );
        // It never writes over a file that exists.
        assert!(host
            .download(&format!("{base}/file"), &t.join("a"), 10)
            .is_err());
    }

    #[test]
    fn a_real_run_reads_the_newest_release_from_ls_refs() {
        let (base, seen) = serve_seen(vec![(
            upload_pack_path(),
            200,
            refs(&["0.1.0", "0.3.0", "0.2.0", "0.4.0-rc.1"]),
        )]);
        let (mut o, _t) = opts("real-ls-refs");
        o.source = source(&base);
        assert_eq!(
            run(&o, &apple_silicon_host(), Mode::Check),
            Ok(Outcome::Available {
                current: v("0.1.0"),
                latest: v("0.3.0")
            })
        );
        // One request, to the git endpoint.
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_rate_limited_api_is_never_asked() {
        // The 2026-12-10 failure: the REST API answering every caller from this
        // address with 403 "API rate limit exceeded", so 0.1.3 could not see
        // 0.1.4. Served here at the path the old updater asked, with the git
        // endpoint working: the update is found, and the API is not touched.
        let api = Box::leak(
            format!("/repos/{REPO}/git/matching-refs/tags/{TAG_PREFIX}").into_boxed_str(),
        );
        let (base, seen) = serve_seen(vec![
            (
                api,
                403,
                br#"{"message":"API rate limit exceeded for 203.0.113.7."}"#.to_vec(),
            ),
            (upload_pack_path(), 200, refs(&["0.1.3", "0.1.4"])),
        ]);
        let (mut o, _t) = opts("real-no-api");
        o.current = v("0.1.3");
        o.source = source(&base);
        assert_eq!(
            run(&o, &apple_silicon_host(), Mode::Check),
            Ok(Outcome::Available {
                current: v("0.1.3"),
                latest: v("0.1.4")
            })
        );
        for req in seen.lock().unwrap().iter() {
            let line = String::from_utf8_lossy(req)
                .lines()
                .next()
                .unwrap_or("")
                .to_string();
            assert!(!line.contains("/repos/"), "the API was asked: {line}");
        }
        // And on this Mac nothing points at the API host at all.
        let gh = Source::github();
        assert!(!format!("{gh:?}").contains("api.github.com"), "{gh:?}");
        assert_eq!(gh.git, "https://github.com");
    }

    #[test]
    fn github_saying_403_or_429_ends_a_real_run_as_try_later() {
        for code in [403u16, 429] {
            let base = serve(vec![(
                upload_pack_path(),
                code,
                b"rate limit exceeded".to_vec(),
            )]);
            let (mut o, _t) = opts("real-rate-limit");
            o.source = source(&base);
            let r = run(&o, &apple_silicon_host(), Mode::Update);
            match &r {
                Ok(Outcome::TryLater(why)) => assert!(
                    why.contains(&code.to_string()) && why.contains("rate limit exceeded"),
                    "{why}"
                ),
                other => panic!("{code}: {other:?}"),
            }
            // What `vrelay update` does with it: one line in the log, and it
            // exits 0 (the result is Ok).
            append_log(&o.log_dir, 0, &o.current, &describe(&r)).unwrap();
            let log = std::fs::read_to_string(log_path(&o.log_dir)).unwrap();
            assert_eq!(log.lines().count(), 1, "{log}");
            assert!(log.contains("try again later"), "{log}");
        }
        // A server error is not "later": it is a failure.
        let base = serve(vec![(upload_pack_path(), 500, b"oops".to_vec())]);
        let (mut o, _t) = opts("real-500");
        o.source = source(&base);
        assert!(matches!(
            run(&o, &apple_silicon_host(), Mode::Update),
            Err(Failure::Failed(_))
        ));
        // Something that is not git (a captive portal's page) is refused.
        let base = serve(vec![(
            upload_pack_path(),
            200,
            b"<html>Sign in to the Wi-Fi</html>".to_vec(),
        )]);
        let (mut o, _t) = opts("real-portal");
        o.source = source(&base);
        assert!(matches!(
            run(&o, &apple_silicon_host(), Mode::Update),
            Err(Failure::Refused(m)) if m.contains("not a git ref list")
        ));
    }

    #[test]
    fn a_dropped_connection_is_try_later_and_a_tls_fault_is_a_failure() {
        use std::net::TcpListener;
        // One connection, answered with `reply` after reading what was sent.
        fn once(reply: &'static [u8]) -> String {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = l.local_addr().unwrap();
            std::thread::spawn(move || {
                if let Ok((mut s, _)) = l.accept() {
                    let mut buf = [0u8; 4096];
                    let _ = s.read(&mut buf);
                    let _ = s.write_all(reply);
                }
            });
            addr.to_string()
        }
        let host = SystemHost::new();
        // The answer says 100 bytes, sends 4 and hangs up: cut off part way.
        let cut = once(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n0000");
        match host.git_upload_pack(&format!("http://{cut}/r.git/git-upload-pack"), b"") {
            Err(NetError::Unreachable(m)) => assert!(m.contains("lost the connection"), "{m}"),
            other => panic!("{other:?}"),
        }
        // HTTPS to something that does not speak TLS: the handshake fails. That
        // does not mend itself by waiting, so it must not be "try later".
        let plain = once(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        match host.git_upload_pack(&format!("https://{plain}/r.git/git-upload-pack"), b"") {
            Err(NetError::Failed(m)) => assert!(m.contains("cannot use"), "{m}"),
            other => panic!("{other:?}"),
        }
        // The same split for any I/O error.
        use std::io::ErrorKind::*;
        for k in [
            TimedOut,
            ConnectionReset,
            ConnectionRefused,
            UnexpectedEof,
            BrokenPipe,
        ] {
            assert!(io_is_transient(k), "{k:?}");
        }
        for k in [InvalidData, PermissionDenied, InvalidInput, Other] {
            assert!(!io_is_transient(k), "{k:?}");
        }
    }

    #[test]
    fn github_out_of_reach_ends_a_real_run_as_try_later() {
        // Nothing listens on port 1: the connection is refused.
        let (mut o, _t) = opts("real-unreachable");
        o.source = source("http://127.0.0.1:1");
        for mode in [Mode::Update, Mode::Check] {
            let r = run(&o, &apple_silicon_host(), mode);
            match &r {
                Ok(Outcome::TryLater(why)) => {
                    assert!(why.contains("cannot reach GitHub"), "{why}")
                }
                other => panic!("{mode:?}: {other:?}"),
            }
            let line = describe(&r);
            assert!(
                line.starts_with("skipped: cannot reach GitHub")
                    && line.ends_with("will try again later"),
                "{line}"
            );
        }
        assert!(std::fs::read_dir(&o.tmp_root).unwrap().next().is_none());
    }

    /// A real host that says it is an Apple silicon Mac, wherever the test
    /// runs: the platform check comes before the network, so a test of what
    /// the network does would otherwise see it refused on a Linux runner.
    fn apple_silicon_host() -> SystemHost {
        SystemHost::new().with_platform("macos", "aarch64")
    }

    #[test]
    fn a_real_host_that_is_not_an_apple_silicon_mac_is_refused_before_the_network() {
        // The address answers nothing: if the network were touched this would
        // be a failure to connect, not a refusal.
        for (os, arch) in [
            ("macos", "x86_64"),
            ("linux", "aarch64"),
            ("linux", "x86_64"),
        ] {
            let (mut o, _t) = opts("real-platform");
            o.source = source("http://127.0.0.1:1");
            let host = SystemHost::new().with_platform(os, arch);
            for mode in [Mode::Update, Mode::Check] {
                let r = run(&o, &host, mode);
                match r {
                    Err(Failure::Refused(why)) => assert!(
                        why.contains("Apple silicon") && why.contains(&format!("{os}/{arch}")),
                        "{why}"
                    ),
                    other => panic!("{os}/{arch} {mode:?}: {other:?}"),
                }
            }
        }
        // The default is the machine the test runs on.
        assert_eq!(
            SystemHost::new().platform(),
            (
                std::env::consts::OS.to_string(),
                std::env::consts::ARCH.to_string()
            )
        );
    }

    #[test]
    fn codesign_is_asked_to_verify_strictly_against_the_requirement() {
        let t = test_dir("real-codesign-args");
        std::fs::create_dir_all(&t).unwrap();
        let stub = t.join("codesign");
        std::fs::write(
            &stub,
            format!(
                "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > {}\n[ -e {}/fail ] && {{ echo 'code failed to satisfy specified code requirement(s)' >&2; exit 3; }}\nexit 0\n",
                t.join("args").display(),
                t.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let host = SystemHost::new().with_codesign(&stub);
        let req = developer_id_requirement("TEAM123456").unwrap();
        host.verify_signature(Path::new("/x/vrelay"), &req).unwrap();
        // Strict, with the requirement written out after `-R=`, then the file.
        assert_eq!(
            std::fs::read_to_string(t.join("args")).unwrap(),
            format!("--verify\n--strict\n-R={req}\n/x/vrelay\n")
        );
        // A binary that does not satisfy it is the error codesign says.
        std::fs::write(t.join("fail"), "").unwrap();
        let err = host
            .verify_signature(Path::new("/x/vrelay"), &req)
            .unwrap_err();
        assert!(err.contains("failed to satisfy"), "{err}");
        // And `-dvv` is read through the same program.
        let err = SystemHost::new()
            .with_codesign(&t.join("missing"))
            .verify_signature(Path::new("/x"), &req)
            .unwrap_err();
        assert!(err.contains("cannot run"), "{err}");
    }

    /// The real `codesign`: a file signed ad hoc is valid, and still is not a
    /// Developer ID Application binary of any team.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_real_codesign_refuses_an_ad_hoc_binary_against_the_requirement() {
        let t = test_dir("real-codesign");
        std::fs::create_dir_all(&t).unwrap();
        let bin = t.join("tool");
        std::fs::copy("/bin/echo", &bin).unwrap();
        let sign = Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            sign.status.success(),
            "{}",
            String::from_utf8_lossy(&sign.stderr)
        );
        let host = SystemHost::new();
        let req = developer_id_requirement("ABCDE12345").unwrap();
        // Plain verification passes: it is validly signed...
        let plain = Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&bin)
            .status()
            .unwrap();
        assert!(plain.success());
        // ...and the requirement is what turns it down.
        let err = host.verify_signature(&bin, &req).unwrap_err();
        assert!(err.contains("requirement"), "{err}");
        assert!(host.signing_info(&bin).unwrap().team_id.is_none());
    }

    #[test]
    fn unpack_staged_version_and_the_rest_with_real_tools() {
        let t = test_dir("real-unpack");
        let src = t.join("src/vrelay-0.2.0");
        std::fs::create_dir_all(src.join("node_modules")).unwrap();
        let script = src.join("vrelay");
        std::fs::write(&script, "#!/bin/sh\necho 'vrelay 0.2.0'\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let tarball = t.join("r.tar.gz");
        let made = Command::new("/usr/bin/tar")
            .args(["--format", "ustar", "-czf"])
            .arg(&tarball)
            .arg("-C")
            .arg(t.join("src"))
            .arg("vrelay-0.2.0")
            .env("COPYFILE_DISABLE", "1")
            .status()
            .unwrap();
        assert!(made.success());
        let into = t.join("out");
        std::fs::create_dir_all(&into).unwrap();
        let host = SystemHost::new();
        host.unpack(&tarball, &into, "vrelay-0.2.0").unwrap();
        assert!(into.join("vrelay-0.2.0/vrelay").is_file());
        // The executable bit survives the unpack.
        assert_eq!(
            std::fs::metadata(into.join("vrelay-0.2.0/vrelay"))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0o111
        );
        let said = host
            .staged_version(&into.join("vrelay-0.2.0/vrelay"))
            .unwrap();
        assert_eq!(parse_banner(&said).unwrap(), v("0.2.0"));
        // A file that is not a tarball is an error, not a half-unpacked tree.
        std::fs::write(t.join("bad.tar.gz"), "nope").unwrap();
        let into2 = t.join("out2");
        std::fs::create_dir_all(&into2).unwrap();
        assert!(host
            .unpack(&t.join("bad.tar.gz"), &into2, "vrelay-0.2.0")
            .is_err());
        assert_eq!(host.platform().0, std::env::consts::OS);
    }

    #[test]
    fn an_unsafe_tarball_is_refused_before_anything_is_extracted() {
        let t = test_dir("real-unpack-unsafe");
        let host = SystemHost::new();
        let build = |name: &str, setup: &dyn Fn(&Path)| -> PathBuf {
            let src = t.join(format!("src-{name}"));
            std::fs::create_dir_all(src.join("vrelay-0.2.0")).unwrap();
            std::fs::write(src.join("vrelay-0.2.0/vrelay"), "bin").unwrap();
            setup(&src.join("vrelay-0.2.0"));
            let out = t.join(format!("{name}.tar.gz"));
            let made = Command::new("/usr/bin/tar")
                .args(["--format", "ustar", "-czf"])
                .arg(&out)
                .arg("-C")
                .arg(&src)
                .arg("vrelay-0.2.0")
                .env("COPYFILE_DISABLE", "1")
                .status()
                .unwrap();
            assert!(made.success());
            out
        };
        type Setup<'a> = &'a dyn Fn(&Path);
        let cases: [(&str, Setup, &str); 3] = [
            (
                "abs-link",
                &|d| std::os::unix::fs::symlink("/etc", d.join("etc")).unwrap(),
                "absolute",
            ),
            (
                "up-link",
                &|d| std::os::unix::fs::symlink("../../outside", d.join("up")).unwrap(),
                "leaves its folder",
            ),
            (
                "two-folders",
                &|d| {
                    std::fs::create_dir_all(d.parent().unwrap().join("second")).unwrap();
                    std::fs::write(d.parent().unwrap().join("second/x"), "x").unwrap();
                },
                "",
            ),
        ];
        for (name, setup, needle) in cases {
            let tarball = build(name, setup);
            let into = t.join(format!("into-{name}"));
            std::fs::create_dir_all(&into).unwrap();
            if name == "two-folders" {
                // The archive holds a second top folder: tar both.
                let both = t.join("both.tar.gz");
                assert!(Command::new("/usr/bin/tar")
                    .args(["--format", "ustar", "-czf"])
                    .arg(&both)
                    .arg("-C")
                    .arg(t.join(format!("src-{name}")))
                    .args(["vrelay-0.2.0", "second"])
                    .status()
                    .unwrap()
                    .success());
                let err = host.unpack(&both, &into, "vrelay-0.2.0").unwrap_err();
                assert!(err.contains("outside the one folder"), "{err}");
            } else {
                let err = host.unpack(&tarball, &into, "vrelay-0.2.0").unwrap_err();
                assert!(err.contains(needle), "{name}: {err}");
            }
            assert!(
                std::fs::read_dir(&into).unwrap().next().is_none(),
                "{name}: something was extracted"
            );
        }
        // The same archive without the unsafe link unpacks.
        let ok = build("ok", &|_| {});
        let into = t.join("into-ok");
        std::fs::create_dir_all(&into).unwrap();
        host.unpack(&ok, &into, "vrelay-0.2.0").unwrap();
        assert!(into.join("vrelay-0.2.0/vrelay").is_file());
    }

    #[test]
    fn install_runs_the_staged_installer_with_from_node_and_the_updating_flag() {
        let t = test_dir("real-install");
        std::fs::create_dir_all(&t).unwrap();
        let installer = t.join("install");
        std::fs::write(
            &installer,
            format!(
                "#!/bin/sh\necho \"$@ updating=$VRELAY_UPDATING\" > {}\n[ -e {}/fail ] && {{ echo 'no good' >&2; exit 3; }}\nexit 0\n",
                t.join("args").display(),
                t.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&installer, std::fs::Permissions::from_mode(0o755)).unwrap();
        let host = SystemHost::new();
        host.install(
            &installer,
            Path::new("/stage/vrelay-0.2.0"),
            Some(Path::new("/n/node")),
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(t.join("args")).unwrap().trim(),
            "--from /stage/vrelay-0.2.0 --node /n/node updating=1"
        );
        std::fs::write(t.join("fail"), "").unwrap();
        let err = host
            .install(&installer, Path::new("/stage/x"), None)
            .unwrap_err();
        assert!(err.contains("no good"), "{err}");
    }
}

// ---- Stale scratch folders ----------------------------------------------------

fn make_old(path: &Path, secs_ago: u64) {
    // utimes on the path itself (a link is not followed with lutimes, which is
    // what these are for).
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        - secs_ago;
    let tv = libc::timeval {
        tv_sec: t as libc::time_t,
        tv_usec: 0,
    };
    // SAFETY: a valid C string and two valid timevals.
    assert_eq!(unsafe { libc::utimes(c.as_ptr(), [tv, tv].as_ptr()) }, 0);
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn an_update_sweeps_the_scratch_folders_an_earlier_one_left_behind() {
    let (mut o, t) = opts("sweep");
    let tmp = o.tmp_root.clone();
    let day = STALE_SCRATCH_SECS;
    let mk = |name: &str, age: u64| {
        let d = tmp.join(name);
        std::fs::create_dir_all(d.join("unpacked/deep")).unwrap();
        std::fs::write(d.join("unpacked/deep/file"), "x").unwrap();
        std::fs::write(d.join(".tar-spool-1"), "spool").unwrap();
        make_old(&d, age);
        d
    };
    let stale = mk("vrelay-update-4242-100", day + 3600);
    let stale2 = mk("vrelay-update-7-999999999", 30 * day);
    let fresh = mk("vrelay-update-4243-101", day - 3600);
    // Names that are not exactly ours, old as they are.
    let other = mk("other-folder", 30 * day);
    let near1 = mk("vrelay-update-abc-1", 30 * day);
    let near2 = mk("vrelay-update-12-", 30 * day);
    let near3 = mk("vrelay-update-12", 30 * day);
    let near4 = mk("my-vrelay-update-12-34", 30 * day);
    // A link with our name pointing at a folder with something in it: neither
    // the link's target nor anything in it is touched, and the link stays.
    let victim = t.join("victim");
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("precious"), "keep").unwrap();
    let link = tmp.join("vrelay-update-55-66");
    std::os::unix::fs::symlink(&victim, &link).unwrap();
    make_old(&victim, 30 * day);
    // A plain file with our name.
    let plain = tmp.join("vrelay-update-77-88");
    std::fs::write(&plain, "file").unwrap();
    make_old(&plain, 30 * day);

    o.now = now_secs();
    assert_eq!(sweep_stale_scratch(&tmp, o.now), 2);
    assert!(
        !stale.exists() && !stale2.exists(),
        "stale folders remained"
    );
    for kept in [&fresh, &other, &near1, &near2, &near3, &near4] {
        assert!(
            kept.join("unpacked/deep/file").exists(),
            "{} went",
            kept.display()
        );
    }
    assert!(std::fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        std::fs::read_to_string(victim.join("precious")).unwrap(),
        "keep"
    );
    assert!(plain.is_file());

    // And a run of an update does it before anything else.
    let stale3 = mk("vrelay-update-99-1", 2 * day);
    let h = Fake::new();
    let _ = run(&o, &h, Mode::Update);
    assert!(!stale3.exists(), "an update did not sweep");
    // A look (no lock, no scratch) leaves them.
    let stale4 = mk("vrelay-update-99-2", 2 * day);
    let _ = run(&o, &Fake::new(), Mode::Check);
    assert!(stale4.exists(), "a look swept");
}

#[test]
fn a_stale_scratch_folder_owned_by_someone_else_is_left_alone() {
    let (o, _t) = opts("sweep-owner");
    let d = o.tmp_root.join("vrelay-update-4242-100");
    std::fs::create_dir_all(d.join("unpacked")).unwrap();
    std::fs::write(d.join("unpacked/file"), "x").unwrap();
    make_old(&d, 30 * STALE_SCRATCH_SECS);
    // SAFETY: geteuid has no preconditions.
    let me = unsafe { libc::geteuid() };
    // As far as the sweep can tell, the folder is another user's.
    let now = now_secs();
    assert_eq!(
        sweep_stale_scratch_owned_by(&o.tmp_root, now, me.wrapping_add(1)),
        0
    );
    assert!(
        d.join("unpacked/file").exists(),
        "a folder of another user was removed"
    );
    // As its owner it goes (and the real entry point is the owner's own).
    assert_eq!(sweep_stale_scratch_owned_by(&o.tmp_root, now, me), 1);
    assert!(!d.exists());
}

#[test]
fn check_unpacked_requires_app() {
    let ver = v("0.2.0");
    let t = test_dir("unpacked-app");
    good_layout(&t, &ver);
    let folder = t.join(folder_name(&ver));
    assert_eq!(check_unpacked(&t, &ver).unwrap(), folder);
    // No app: refused, naming it.
    let app = folder.join("Vitruvian Desktop Relay.app");
    std::fs::remove_dir_all(&app).unwrap();
    let err = check_unpacked(&t, &ver).unwrap_err();
    assert!(
        err.contains("Vitruvian Desktop Relay.app is missing"),
        "{err}"
    );
    // A file where the app should be, or a link to a folder: refused too.
    std::fs::write(&app, "not a bundle").unwrap();
    assert!(check_unpacked(&t, &ver)
        .unwrap_err()
        .contains("Vitruvian Desktop Relay.app is missing"));
    std::fs::remove_file(&app).unwrap();
    std::os::unix::fs::symlink("node_modules", &app).unwrap();
    assert!(check_unpacked(&t, &ver)
        .unwrap_err()
        .contains("Vitruvian Desktop Relay.app is missing"));
    // And an updater refuses such a release before running its installer.
    fn no_app(into: &Path, ver: &Version) {
        good_layout(into, ver);
        std::fs::remove_dir_all(
            into.join(folder_name(ver))
                .join("Vitruvian Desktop Relay.app"),
        )
        .unwrap();
    }
    let (o, _t) = opts("layout-no-app");
    let mut h = Fake::new();
    h.layout = no_app;
    match run(&o, &h, Mode::Update) {
        Err(Failure::Refused(why)) => {
            assert!(
                why.contains("Vitruvian Desktop Relay.app is missing"),
                "{why}"
            )
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(h.installed(), 0);
}
