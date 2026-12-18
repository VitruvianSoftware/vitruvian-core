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

//! The real `package` target, run unsigned (as in CI, on Linux): it writes
//! the tarball and checksum the design names, the tarball holds the one
//! folder with the real pinned desktop-commander and a `rg` that runs, and
//! the checksum is the tarball's. Builds `layout.rs` on its own, like
//! `package_test.rs`, so only a change to the package (dc/) or the
//! packaging runs this test and its npm fetch.

#![allow(dead_code)]

#[path = "layout.rs"]
mod layout;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use vitruvian_relay_connector::tarcheck::{unpack_file, LIMITS};

fn runfiles() -> PathBuf {
    std::env::var_os("RUNFILES_DIR")
        .or_else(|| std::env::var_os("TEST_SRCDIR"))
        .map(PathBuf::from)
        .expect("run under bazel test")
}

/// The hermetic Node from `VRELAY_TEST_NODE` (`$(NODE_PATH)`).
fn hermetic_node() -> PathBuf {
    let rel = std::env::var("VRELAY_TEST_NODE").expect("VRELAY_TEST_NODE is set in BUILD");
    let mut candidates = vec![PathBuf::from(&rel)];
    if let Some(inside) = rel.strip_prefix("external/") {
        candidates.push(runfiles().join(inside));
    }
    candidates.push(runfiles().join("_main").join(&rel));
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| panic!("no node at {rel}"))
}

/// Every link under `dir`, with where it points: relative, and resolving to
/// something that exists inside `root`. Returns how many links it saw.
fn walk_links(root: &Path, dir: &Path, dangling: &mut Vec<String>) -> usize {
    let mut seen = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let m = std::fs::symlink_metadata(&p).unwrap();
        if m.file_type().is_symlink() {
            seen += 1;
            let t = std::fs::read_link(&p).unwrap();
            match std::fs::canonicalize(&p) {
                Err(e) => dangling.push(format!("{} -> {}: {e}", p.display(), t.display())),
                Ok(real) if !real.starts_with(root) => dangling.push(format!(
                    "{} -> {} leaves the tree",
                    p.display(),
                    real.display()
                )),
                Ok(_) => {}
            }
            if !t.is_relative() {
                dangling.push(format!("{} -> {} is absolute", p.display(), t.display()));
            }
        } else if m.is_dir() {
            seen += walk_links(root, &p, dangling);
        }
    }
    seen
}

fn tar_list(tarball: &Path) -> Vec<String> {
    let out = Command::new("tar")
        .arg("-tzf")
        .arg(tarball)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| l.trim_end_matches('/').to_string())
        .collect()
}

/// The folder for this run's files, under `name`.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The real `package` target run once, unsigned and with no setup app, for
/// both tests to look at (neither changes it). Each run copies, seals and
/// packs desktop-commander's ~93,000 files (756 MB); the time goes on the
/// disk, so sharing this run saves a third of the work.
fn plain_package() -> &'static Path {
    static OUT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    OUT.get_or_init(|| {
        let rf = runfiles();
        let package = rf.join("_main/apps/suites/vitruvian-relay/connector/scripts/package");
        assert!(package.is_file(), "{}", package.display());
        let out = scratch("vrelay-package-target");
        let ran = Command::new(&package)
            .arg("--out")
            .arg(&out)
            .arg("--allow-any-platform")
            .env("RUNFILES_DIR", &rf)
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );
        out
    })
}

#[test]
fn the_package_target_makes_the_release_tarball() {
    let rf = runfiles();
    let out = plain_package();
    // What this test unpacks and runs goes here, not beside the package.
    let work = scratch("vrelay-package-target-work");
    std::fs::create_dir_all(&work).unwrap();

    // The version is src/version.rs's: read it the way release-please does.
    let version_rs = std::fs::read_to_string(
        rf.join("_main/apps/suites/vitruvian-relay/connector/src/version.rs"),
    )
    .unwrap();
    let version = version_rs
        .lines()
        .find(|l| l.starts_with("pub const VERSION") && l.contains("x-release-please-version"))
        .and_then(|l| l.split('"').nth(1))
        .expect("a version on the marker line")
        .to_string();
    let name = format!("vrelay-{version}-darwin-arm64.tar.gz");
    let tarball = out.join(&name);
    let sum = out.join(format!("{name}.sha256"));
    assert!(tarball.is_file() && sum.is_file());
    // The only things in the output folder: no stage left behind.
    let mut files: Vec<_> = std::fs::read_dir(out)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    let mcpb = format!("vitruvian-desktop-relay-mcp-{version}.mcpb");
    let mut want = vec![name.clone(), format!("{name}.sha256"), mcpb.clone()];
    want.sort();
    assert_eq!(files, want);

    let folder = format!("vrelay-{version}");
    let names = tar_list(&tarball);
    assert!(
        names
            .iter()
            .all(|n| n == &folder || n.starts_with(&format!("{folder}/"))),
        "{names:#?}"
    );
    for want in [
        "vrelay",
        "install",
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
        // A link into pnpm's store, which is in the tarball too.
        "node_modules/@wonderwhy-er/desktop-commander",
        // The app vrelay runs from, beside the bare vrelay that updaters up
        // to 0.1.5 look for.
        "Vitruvian Desktop Relay.app",
        "Vitruvian Desktop Relay.app/Contents",
        "Vitruvian Desktop Relay.app/Contents/Info.plist",
        "Vitruvian Desktop Relay.app/Contents/PkgInfo",
        "Vitruvian Desktop Relay.app/Contents/MacOS",
        "Vitruvian Desktop Relay.app/Contents/MacOS/vrelay",
        "Vitruvian Desktop Relay.app/Contents/Resources",
        "Vitruvian Desktop Relay.app/Contents/Resources/AppIcon.icns",
    ] {
        let full = format!("{folder}/{want}");
        assert!(
            names.iter().any(|n| n == &full),
            "{full} not in the tarball"
        );
    }
    // The Claude Desktop extension is zipped from the very files the sealed
    // plugin folder holds: its manifest and launcher are byte for byte the
    // tarball's.
    let zip = std::fs::read(out.join(&mcpb)).unwrap();
    assert!(zip.starts_with(b"PK\x03\x04"), "the .mcpb is not a zip");
    for f in ["manifest.json", "server/launch.sh"] {
        let in_tar = format!("{folder}/plugin/claude-desktop/{f}");
        assert!(
            names.iter().any(|n| n == &in_tar),
            "{in_tar} not in the tarball"
        );
        let bytes = Command::new("tar")
            .arg("-xzOf")
            .arg(&tarball)
            .arg(&in_tar)
            .output()
            .unwrap()
            .stdout;
        assert!(!bytes.is_empty(), "{in_tar} is empty");
        assert!(
            zip.windows(bytes.len()).any(|w| w == bytes.as_slice()),
            "{f} in the .mcpb is not the tarball's"
        );
        assert!(
            zip.windows(f.len()).any(|w| w == f.as_bytes()),
            "{f} is not named in the .mcpb"
        );
    }
    assert!(
        names
            .iter()
            .any(|n| n.ends_with("/@wonderwhy-er/desktop-commander/dist/index.js")),
        "desktop-commander's entry point is not in the tarball"
    );
    assert!(
        !names.iter().any(|n| n.contains("/._")),
        "macOS metadata in the tarball"
    );
    // Plain ustar: nothing but files, folders and symlinks, which is all the
    // updater's reader accepts (no PAX or GNU extension, no hard link).
    let listing = Command::new("tar")
        .arg("-tvzf")
        .arg(&tarball)
        .output()
        .unwrap();
    let kinds: std::collections::BTreeSet<char> = String::from_utf8(listing.stdout)
        .unwrap()
        .lines()
        .map(|l| l.chars().next().unwrap())
        .collect();
    assert_eq!(kinds, ['-', 'd', 'l'].into_iter().collect(), "{kinds:?}");
    assert!(
        !names.iter().any(|n| n.contains("PaxHeader")),
        "a PAX header is in the tarball"
    );
    let raw = Command::new("/usr/bin/gzip")
        .arg("-dc")
        .arg(&tarball)
        .output()
        .unwrap()
        .stdout;
    assert_eq!(
        &raw[257..265],
        b"ustar\x0000",
        "the first header is not ustar"
    );

    // The checksum is the tarball's, in `shasum -a 256` form.
    let line = std::fs::read_to_string(&sum).unwrap();
    let (hash, file) = line
        .trim_end()
        .split_once("  ")
        .expect("hash, two spaces, name");
    assert_eq!(file, name);
    if let Ok(o) = Command::new("shasum")
        .args(["-a", "256"])
        .arg(&tarball)
        .output()
    {
        if o.status.success() {
            assert_eq!(
                String::from_utf8_lossy(&o.stdout).split_whitespace().next(),
                Some(hash)
            );
        }
    }

    // Unpacked by the updater's own reader (the one `vrelay update` uses; no
    // `tar` involved): the copy stands alone and holds an rg that runs.
    let unpacked = work.join("unpacked");
    std::fs::create_dir_all(&unpacked).unwrap();
    let said = unpack_file(&tarball, &unpacked, &LIMITS, &folder).unwrap();
    assert_eq!(
        said.entries as usize,
        names.len(),
        "entries unpacked vs listed"
    );
    // It is the tree `tar` sees: same names.
    {
        let mut on_disk = Vec::new();
        fn collect(base: &Path, dir: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                out.push(p.strip_prefix(base).unwrap().display().to_string());
                if std::fs::symlink_metadata(&p).unwrap().is_dir() {
                    collect(base, &p, out);
                }
            }
        }
        collect(&unpacked, &unpacked, &mut on_disk);
        on_disk.sort();
        let mut want = names.clone();
        want.sort();
        assert_eq!(on_disk, want);
    }
    // Zero dangling links, none absolute, every one resolving inside the tree.
    let root = std::fs::canonicalize(unpacked.join(&folder)).unwrap();
    let mut dangling = Vec::new();
    let links = walk_links(&root, &root, &mut dangling);
    assert!(
        links > 100,
        "only {links} links: is the store in the tarball?"
    );
    assert!(
        dangling.is_empty(),
        "{} dangling:\n{}",
        dangling.len(),
        dangling.join("\n")
    );
    // desktop-commander answers MCP `initialize` (and lists its tools) over
    // stdio, from this unpacked tree, under the bundled Node.
    desktop_commander_answers(&unpacked.join(&folder).join("node_modules"), &work);
    let nm = unpacked.join(&folder).join("node_modules");
    let platform = layout::rg_platform().expect("a platform @vscode/ripgrep ships");
    assert!(nm.join(layout::DC_PACKAGE).join(layout::DC_ENTRY).is_file());
    let rg = layout::find_rg(&nm, &platform).unwrap();
    let v = Command::new(&rg).arg("--version").output().unwrap();
    assert!(String::from_utf8_lossy(&v.stdout).starts_with("ripgrep "));
    // The installer in the tarball is the real one: it says how to use it.
    let usage = Command::new(unpacked.join(&folder).join("install"))
        .arg("--bogus")
        .output()
        .unwrap();
    assert!(!usage.status.success());
    assert!(String::from_utf8_lossy(&usage.stderr).contains("--from"));
    // The installer in the tarball is sealed with the hashes of the folder it
    // came in: it accepts that folder, and not the folder with one byte changed.
    let sealed = unpacked.join(&folder).join("install");
    let verify = |install: &Path| {
        Command::new(install)
            .arg("--verify-payload")
            .arg(unpacked.join(&folder))
            .output()
            .unwrap()
    };
    let ok = verify(&sealed);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    // The Bazel build of the same installer carries no seal and refuses a release.
    let bazel_install = rf.join("_main/apps/suites/vitruvian-relay/connector/scripts/install");
    assert_ne!(
        std::fs::read(&bazel_install).unwrap(),
        std::fs::read(&sealed).unwrap(),
        "the tarball's install was not sealed"
    );
    let unsealed = verify(&bazel_install);
    assert!(!unsealed.status.success());
    assert!(String::from_utf8_lossy(&unsealed.stderr).contains("not sealed"));
    // One byte of desktop-commander changes: refused.
    let entry = std::fs::canonicalize(nm.join(layout::DC_PACKAGE).join(layout::DC_ENTRY)).unwrap();
    let mut bytes = std::fs::read(&entry).unwrap();
    let original = bytes.clone();
    bytes[0] ^= 1;
    std::fs::write(&entry, &bytes).unwrap();
    let tampered = verify(&sealed);
    assert!(!tampered.status.success());
    assert!(
        String::from_utf8_lossy(&tampered.stderr).contains("does not match"),
        "{}",
        String::from_utf8_lossy(&tampered.stderr)
    );
    std::fs::write(&entry, original).unwrap();
    assert!(
        verify(&sealed).status.success(),
        "restored, it is accepted again"
    );
    // `vrelay version` is the version in the tarball's name.
    let said = Command::new(unpacked.join(&folder).join("vrelay"))
        .arg("version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&said.stdout).trim(),
        format!("vrelay {version}")
    );
    // So is the app's, which is the same program.
    let app = unpacked.join(&folder).join("Vitruvian Desktop Relay.app");
    let said = Command::new(app.join("Contents/MacOS/vrelay"))
        .arg("version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&said.stdout).trim(),
        format!("vrelay {version}")
    );
    let plist = std::fs::read_to_string(app.join("Contents/Info.plist")).unwrap();
    assert!(
        plist.contains("<string>dev.vitruvian.vrelay</string>")
            && plist.contains(&format!("<string>{version}</string>")),
        "{plist}"
    );
    let _ = std::fs::remove_dir_all(&work);
}

/// Runs desktop-commander as the bridge does (the bundled Node, telemetry off,
/// no flag fetch, `--no-onboarding`), in a scratch HOME with no config yet (a
/// first run), and with stand-ins for `open` and `xdg-open` that fail the test
/// if anything calls them: a welcome page must never open from here.
fn desktop_commander_answers(nm: &Path, scratch: &Path) {
    use std::sync::mpsc;
    use std::time::Duration;
    let home = scratch.join("dc-home");
    let bin = scratch.join("dc-bin");
    let opened = scratch.join("dc-opened");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    for stub in ["open", "xdg-open"] {
        let path = bin.join(stub);
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\necho \"{stub} $*\" >> {}\nexit 0\n",
                opened.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let entry = nm.join(layout::DC_PACKAGE).join(layout::DC_ENTRY);
    let mut child = Command::new(hermetic_node())
        .arg(&entry)
        .arg(vitruvian_relay_connector::bridge::NO_ONBOARDING)
        .env_clear()
        .env("HOME", &home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("DESKTOP_COMMANDER_DISABLE_TELEMETRY", "1")
        .env("DC_FLAG_URL", "http://127.0.0.1:9/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start node");
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel::<serde_json::Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str(&line) {
                let _ = tx.send(v);
            }
        }
    });
    let ask = |stdin: &mut std::process::ChildStdin,
               id: u64,
               method: &str,
               params: serde_json::Value|
     -> serde_json::Value {
        let req =
            serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(stdin, "{req}").unwrap();
        stdin.flush().unwrap();
        loop {
            let v = rx
                .recv_timeout(Duration::from_secs(60))
                .unwrap_or_else(|_| panic!("desktop-commander did not answer {method}"));
            if v["id"] == id {
                return v;
            }
        }
    };
    let init = ask(
        &mut stdin,
        1,
        "initialize",
        serde_json::json!({
            "protocolVersion": vitruvian_relay_connector::bridge::PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {"name": "vrelay", "version": "0.0.0"},
        }),
    );
    assert!(init["result"]["serverInfo"]["name"].is_string(), "{init}");
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})
    )
    .unwrap();
    let tools = ask(&mut stdin, 2, "tools/list", serde_json::json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .expect("a tool list")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for want in ["read_file", "start_process"] {
        assert!(names.contains(&want), "{want} not in {names:?}");
    }
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        !opened.exists(),
        "desktop-commander tried to open a browser: {}",
        std::fs::read_to_string(&opened).unwrap_or_default()
    );
}

#[test]
fn a_release_is_not_built_for_the_wrong_version_or_off_a_mac() {
    let rf = runfiles();
    let package = rf.join("_main/apps/suites/vitruvian-relay/connector/scripts/package");
    let out = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("vrelay-package-refused-{}", std::process::id()));
    // A tag that is not this build's version.
    let ran = Command::new(&package)
        .args([
            "--allow-any-platform",
            "--expect-version",
            "99.0.0",
            "--out",
        ])
        .arg(&out)
        .env("RUNFILES_DIR", &rf)
        .output()
        .unwrap();
    assert!(!ran.status.success());
    let err = String::from_utf8_lossy(&ran.stderr);
    assert!(
        err.contains("99.0.0") && err.contains("version.rs"),
        "{err}"
    );
    assert!(
        !out.exists(),
        "nothing is written when the version is wrong"
    );
    // Without --allow-any-platform, off an Apple silicon Mac.
    if (std::env::consts::OS, std::env::consts::ARCH) != ("macos", "aarch64") {
        let ran = Command::new(&package)
            .arg("--out")
            .arg(&out)
            .env("RUNFILES_DIR", &rf)
            .output()
            .unwrap();
        assert!(!ran.status.success());
        assert!(String::from_utf8_lossy(&ran.stderr).contains("Apple silicon"));
        assert!(!out.exists());
    }
}

/// The same `package` target with `--setup-app`: the setup window (a stand-in
/// app, since the real one is a macOS-only Bazel target) is inside the app in
/// the tarball, the installer's seal covers it, and the rest of the listing is
/// what it is without the flag. Unsigned, so on a Mac it is signed ad hoc, with
/// the real `codesign`, nested app first.
#[test]
fn the_package_target_puts_the_setup_app_inside_the_app_when_given_one() {
    let rf = runfiles();
    let package = rf.join("_main/apps/suites/vitruvian-relay/connector/scripts/package");
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("vrelay-package-setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    // A stand-in setup app that codesign accepts on a Mac: an Info.plist
    // naming the executable, and a real Mach-O (the vrelay binary) as it.
    let app = base.join("src/Vitruvian Desktop Relay Setup.app");
    std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    std::fs::write(
        app.join("Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>VitruvianDesktopRelaySetup</string>
<key>CFBundleIdentifier</key><string>dev.vitruvian.vrelay.setup</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
"#,
    )
    .unwrap();
    std::fs::copy(
        rf.join("_main/apps/suites/vitruvian-relay/connector/vrelay"),
        app.join("Contents/MacOS/VitruvianDesktopRelaySetup"),
    )
    .unwrap();
    let run = |out: &Path, setup: Option<&Path>| {
        let mut cmd = Command::new(&package);
        cmd.arg("--out")
            .arg(out)
            .arg("--allow-any-platform")
            .env("RUNFILES_DIR", &rf);
        if let Some(s) = setup {
            cmd.arg("--setup-app").arg(s);
        }
        let ran = cmd.output().unwrap();
        assert!(
            ran.status.success(),
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );
        String::from_utf8_lossy(&ran.stdout).into_owned()
    };
    let tarball_of = |out: &Path| {
        std::fs::read_dir(out)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().ends_with(".tar.gz"))
            .expect("a tarball")
    };
    let without = plain_package();
    let with = base.join("with");
    let said = run(&with, Some(&app));
    assert!(said.contains("Vitruvian Desktop Relay Setup.app"), "{said}");
    let before = tar_list(&tarball_of(without));
    let after = tar_list(&tarball_of(&with));
    let nested = "Contents/Helpers/Vitruvian Desktop Relay Setup.app";
    let exe = format!("{nested}/Contents/MacOS/VitruvianDesktopRelaySetup");
    let folder = before[0].clone();
    let app_in = format!("{folder}/Vitruvian Desktop Relay.app");
    assert!(
        !before
            .iter()
            .any(|n| n.starts_with(&format!("{app_in}/Contents/Helpers"))),
        "the flag was not given, but the app holds a helper"
    );
    for want in [nested.to_string(), exe] {
        let full = format!("{app_in}/{want}");
        assert!(after.iter().any(|n| n == &full), "{full} not in {after:#?}");
    }
    // Everything else is the same entries; only the helper's were added
    // (the app's signature files, if signed on a Mac, are inside the app's
    // own folders, so they are left out of the comparison).
    let helper = format!("{app_in}/Contents/Helpers");
    let strip = |names: &[String]| -> Vec<String> {
        names
            .iter()
            .filter(|n| !n.contains("/_CodeSignature"))
            .cloned()
            .collect()
    };
    let added: Vec<String> = strip(&after)
        .into_iter()
        .filter(|n| !strip(&before).contains(n))
        .collect();
    assert!(
        added
            .iter()
            .all(|n| n == &helper || n.starts_with(&format!("{helper}/"))),
        "{added:#?}"
    );
    assert!(strip(&before).iter().all(|n| after.contains(n)));
    // The installer in the tarball is sealed with the helper in the app: it
    // accepts the folder, and not the folder with the helper changed.
    let unpacked = base.join("unpacked");
    std::fs::create_dir_all(&unpacked).unwrap();
    unpack_file(&tarball_of(&with), &unpacked, &LIMITS, &folder).unwrap();
    let verify = || {
        Command::new(unpacked.join(&folder).join("install"))
            .arg("--verify-payload")
            .arg(unpacked.join(&folder))
            .output()
            .unwrap()
    };
    let ok = verify();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let helper_exe = unpacked
        .join(&folder)
        .join("Vitruvian Desktop Relay.app/Contents/Helpers/Vitruvian Desktop Relay Setup.app/Contents/MacOS/VitruvianDesktopRelaySetup");
    let mut bytes = std::fs::read(&helper_exe).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&helper_exe, bytes).unwrap();
    let tampered = verify();
    assert!(!tampered.status.success());
    assert!(
        String::from_utf8_lossy(&tampered.stderr).contains("does not match"),
        "{}",
        String::from_utf8_lossy(&tampered.stderr)
    );
    // Something that is not a setup app is refused before anything is written.
    let bad = base.join("bad");
    let ran = Command::new(&package)
        .arg("--out")
        .arg(&bad)
        .arg("--allow-any-platform")
        .arg("--setup-app")
        .arg(base.join("nowhere.zip"))
        .env("RUNFILES_DIR", &rf)
        .output()
        .unwrap();
    assert!(!ran.status.success());
    assert!(String::from_utf8_lossy(&ran.stderr).contains("nowhere.zip"));
    assert!(
        !std::fs::read_dir(&bad)
            .map(|d| d.count() > 0)
            .unwrap_or(false),
        "a refused package left files behind"
    );
    let _ = std::fs::remove_dir_all(&base);
}
