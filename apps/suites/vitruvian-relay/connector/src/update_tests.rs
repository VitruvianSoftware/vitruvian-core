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

fn refs(versions: &[&str]) -> String {
    let items: Vec<String> = versions
        .iter()
        .map(|t| format!(r#"{{"ref":"refs/tags/{TAG_PREFIX}{t}"}}"#))
        .collect();
    format!("[{}]", items.join(","))
}

/// Everything outside the process, scripted. `Mutex`es because the trait
/// takes `&self`.
struct Fake {
    platform: (String, String),
    refs: String,
    /// Asset name -> bytes; a name not here is a 404.
    assets: HashMap<String, Vec<u8>>,
    /// The file name (`vrelay`, `install`, or `running`) -> its Team ID.
    teams: HashMap<&'static str, Option<&'static str>>,
    /// File names `codesign --verify` rejects.
    unverified: HashSet<&'static str>,
    banner: String,
    install_error: Option<String>,
    /// What `get` and `download` fail with, when they do.
    get_error: Option<NetError>,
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
            install_error: None,
            get_error: None,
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
    fn get(&self, url: &str) -> std::result::Result<String, NetError> {
        self.urls.lock().unwrap().push(url.to_string());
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
    fn verify_signature(&self, path: &Path) -> Result<()> {
        if self.unverified.contains(name_of(path)) {
            Err("a sealed resource is missing or invalid".into())
        } else {
            Ok(())
        }
    }
    fn signing_info(&self, path: &Path) -> Result<SigningInfo> {
        Ok(SigningInfo {
            authority: Some("Developer ID Application: Some One (TEAM123456)".into()),
            team_id: self.teams[name_of(path)].map(str::to_string),
        })
    }
    fn unpack(&self, _tarball: &Path, into: &Path) -> Result<()> {
        let ver = v("0.2.0");
        (self.layout)(into, &ver);
        Ok(())
    }
    fn staged_version(&self, _vrelay: &Path) -> Result<String> {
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
                api: "https://api.test".into(),
                download: "https://dl.test".into(),
            },
            node: None,
            env_switch: None,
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
            "https://api.test/repos/VitruvianSoftware/vitruvian-core/git/matching-refs/tags/vitruvian-relay-connector-v",
            "https://dl.test/VitruvianSoftware/vitruvian-core/releases/download/vitruvian-relay-connector-v0.2.0/vrelay-0.2.0-darwin-arm64.tar.gz.sha256",
            "https://dl.test/VitruvianSoftware/vitruvian-core/releases/download/vitruvian-relay-connector-v0.2.0/vrelay-0.2.0-darwin-arm64.tar.gz",
        ]
    );
    let installs = h.installs.lock().unwrap();
    assert_eq!(installs.len(), 1);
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
    assert_eq!(newest_tag("[]").unwrap(), None);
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
    // Garbage from the API is not trusted either.
    assert!(newest_tag("not json").is_err());
    assert!(newest_tag(r#"{"message":"rate limited"}"#).is_err());
    assert!(newest_tag(r#"[{"ref":7}]"#).is_err());
}

#[test]
fn a_tag_of_another_product_is_not_a_vrelay_release() {
    let json = r#"[{"ref":"refs/tags/vitruvian-speaker-v9.0.0"},{"ref":"refs/tags/vitruvian-relay-connector-v0.2.0"}]"#;
    assert_eq!(newest_tag(json).unwrap(), Some(v("0.2.0")));
}

#[test]
fn no_release_yet_is_not_an_error() {
    let (o, _t) = opts("none");
    let mut h = Fake::new();
    h.refs = "[]".into();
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
            &format!("{which} in the release is not validly signed"),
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
fn a_rate_limit_is_try_later_not_an_error() {
    // Asking for the tag list, and downloading, with either status.
    for (which, code) in [
        ("get", 403),
        ("get", 429),
        ("download", 403),
        ("download", 429),
    ] {
        let (o, t) = opts("rate-limit");
        let mut h = Fake::new();
        let limited = NetError::RateLimited(format!("HTTP {code}"));
        if which == "get" {
            h.get_error = Some(limited);
        } else {
            h.download_error = Some(limited);
        }
        let r = run(&o, &h, Mode::Update);
        match &r {
            Ok(Outcome::TryLater(why)) => assert!(why.contains(&code.to_string()), "{why}"),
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
    // Any other network failure is still a failure.
    let (o, _t) = opts("net-failure");
    let mut h = Fake::new();
    h.get_error = Some(NetError::Failed("cannot reach api.test".into()));
    assert_eq!(
        run(&o, &h, Mode::Update),
        Err(Failure::Failed("cannot reach api.test".into()))
    );
}

#[test]
fn a_second_update_does_not_start_while_one_runs() {
    let (o, _t) = opts("busy");
    let held = update_lock(&o.state_dir).unwrap().unwrap();
    let h = Fake::new();
    assert_eq!(run(&o, &h, Mode::Update), Ok(Outcome::Busy));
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

// ---- The real host, against a local server and real tools ----------------

mod real {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Serves `routes` (path -> status and body) on 127.0.0.1 until the
    /// test ends. Returns the base URL.
    fn serve(routes: Vec<(&'static str, u16, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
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
        base
    }

    #[test]
    fn get_download_and_the_size_limit() {
        let base = serve(vec![
            ("/refs", 200, b"[1,2]".to_vec()),
            ("/file", 200, b"0123456789".to_vec()),
            (
                "/limited",
                403,
                br#"{"message":"API rate limit exceeded"}"#.to_vec(),
            ),
        ]);
        let host = SystemHost::new();
        assert_eq!(host.get(&format!("{base}/refs")).unwrap(), "[1,2]");
        match host.get(&format!("{base}/limited")).unwrap_err() {
            NetError::RateLimited(m) => {
                assert!(
                    m.contains("403") && m.contains("API rate limit exceeded"),
                    "{m}"
                )
            }
            other => panic!("{other:?}"),
        }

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
    fn github_saying_403_or_429_ends_a_real_run_as_try_later() {
        let refs = format!("/repos/{REPO}/git/matching-refs/tags/{TAG_PREFIX}");
        let refs: &'static str = Box::leak(refs.into_boxed_str());
        for code in [403u16, 429] {
            let base = serve(vec![(
                refs,
                code,
                br#"{"message":"API rate limit exceeded"}"#.to_vec(),
            )]);
            let (mut o, _t) = opts("real-rate-limit");
            o.source = Source {
                api: base.clone(),
                download: base,
            };
            let r = run(&o, &SystemHost::new(), Mode::Update);
            match &r {
                Ok(Outcome::TryLater(why)) => assert!(
                    why.contains(&code.to_string()) && why.contains("API rate limit exceeded"),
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
        let base = serve(vec![(refs, 500, b"oops".to_vec())]);
        let (mut o, _t) = opts("real-500");
        o.source = Source {
            api: base.clone(),
            download: base,
        };
        assert!(matches!(
            run(&o, &SystemHost::new(), Mode::Update),
            Err(Failure::Failed(_))
        ));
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
            .arg("-czf")
            .arg(&tarball)
            .arg("-C")
            .arg(t.join("src"))
            .arg("vrelay-0.2.0")
            .status()
            .unwrap();
        assert!(made.success());
        let into = t.join("out");
        std::fs::create_dir_all(&into).unwrap();
        let host = SystemHost::new();
        host.unpack(&tarball, &into).unwrap();
        assert!(into.join("vrelay-0.2.0/vrelay").is_file());
        let said = host
            .staged_version(&into.join("vrelay-0.2.0/vrelay"))
            .unwrap();
        assert_eq!(parse_banner(&said).unwrap(), v("0.2.0"));
        // A file that is not a tarball is an error, not a half-unpacked tree.
        std::fs::write(t.join("bad.tar.gz"), "nope").unwrap();
        let into2 = t.join("out2");
        std::fs::create_dir_all(&into2).unwrap();
        assert!(host.unpack(&t.join("bad.tar.gz"), &into2).is_err());
        assert_eq!(host.platform().0, std::env::consts::OS);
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
