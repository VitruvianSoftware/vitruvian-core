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

use std::path::{Path, PathBuf};
use std::process::Command;

fn runfiles() -> PathBuf {
    std::env::var_os("RUNFILES_DIR")
        .or_else(|| std::env::var_os("TEST_SRCDIR"))
        .map(PathBuf::from)
        .expect("run under bazel test")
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

#[test]
fn the_package_target_makes_the_release_tarball() {
    let rf = runfiles();
    let package = rf.join("_main/apps/suites/vitruvian-relay/connector/scripts/package");
    assert!(package.is_file(), "{}", package.display());
    let out = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("vrelay-package-target-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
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
    let mut files: Vec<_> = std::fs::read_dir(&out)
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

    // Unpacked: the copy stands alone and holds an rg that runs.
    let unpacked = out.join("unpacked");
    std::fs::create_dir_all(&unpacked).unwrap();
    assert!(Command::new("tar")
        .arg("-xzf")
        .arg(&tarball)
        .arg("-C")
        .arg(&unpacked)
        .status()
        .unwrap()
        .success());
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
    let _ = std::fs::remove_dir_all(&out);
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
