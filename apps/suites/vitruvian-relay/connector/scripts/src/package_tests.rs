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

//! The release tarball's layout, against fake inputs and a fake `codesign`.
//! (The real package, through the real `package` target, is
//! `package_tarball_test`.)

use crate::layout::{self, fake_package, rg_platform, test_dir};
use crate::package::*;
use crate::{Inputs, Tools};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use vitruvian_relay_connector::update::{check_unpacked, parse_checksum, sha256_hex, tarball_name};
use vitruvian_relay_connector::version::Version;

fn v() -> Version {
    Version::parse("0.3.1").unwrap()
}

fn inputs(t: &Path, with_plugin: bool) -> PackageInputs {
    let put = |name: &str, body: &str| {
        let p = t.join("in").join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, body).unwrap();
        p
    };
    let nm = t.join("in/node_modules");
    fake_package(&nm, &rg_platform().unwrap());
    // Bazel's runfiles hold absolute links into its output tree.
    std::os::unix::fs::symlink(put("real-extra.js", "// extra\n"), nm.join("extra.js")).unwrap();
    let plugin = with_plugin.then(|| {
        put("plugin/.claude-plugin/plugin.json", "{}");
        put("plugin/skills/vrelay-setup/SKILL.md", "# setup\n");
        t.join("in/plugin")
    });
    PackageInputs {
        vrelay: put("vrelay", "#!/bin/sh\necho vrelay\n"),
        install: {
            let p = put("install", "#!/bin/sh\necho install\n");
            let mut bytes = std::fs::read(&p).unwrap();
            bytes.extend(crate::payload::unfilled_slot());
            std::fs::write(&p, bytes).unwrap();
            p
        },
        plist: put("main.plist", "<main/>"),
        update_plist: put("update.plist", "<update/>"),
        node_modules: nm,
        plugin,
    }
}

fn listing(tarball: &Path) -> Vec<String> {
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
    let mut names: Vec<String> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| l.trim_end_matches('/').to_string())
        .collect();
    names.sort();
    names
}

fn build(t: &Path, with_plugin: bool) -> (PathBuf, Packaged) {
    let i = inputs(t, with_plugin);
    let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
    let packaged = pack(&folder, &v(), &t.join("out"), Path::new("tar")).unwrap();
    (folder, packaged)
}

#[test]
fn the_folder_holds_what_the_design_says() {
    let t = test_dir("pkg-layout");
    let (folder, p) = build(&t, false);
    assert_eq!(folder.file_name().unwrap(), "vrelay-0.3.1");
    let names = listing(&p.tarball);
    for want in [
        "vrelay-0.3.1",
        "vrelay-0.3.1/vrelay",
        "vrelay-0.3.1/install",
        "vrelay-0.3.1/com.vitruvian.vrelay.plist",
        "vrelay-0.3.1/com.vitruvian.vrelay.update.plist",
        "vrelay-0.3.1/node_modules",
        "vrelay-0.3.1/node_modules/@wonderwhy-er/desktop-commander",
    ] {
        assert!(
            names.iter().any(|n| n == want),
            "{want} missing from {names:#?}"
        );
    }
    // One folder, nothing outside it, and no plugin yet.
    assert!(
        names.iter().all(|n| n.starts_with("vrelay-0.3.1")),
        "{names:#?}"
    );
    assert!(!names.iter().any(|n| n.contains("/plugin")), "{names:#?}");
    // No macOS metadata files.
    assert!(!names.iter().any(|n| n.contains("/._")), "{names:#?}");
    // The binaries are executable, the plists are not.
    let mode = |n: &str| {
        std::fs::metadata(folder.join(n))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    assert_eq!(mode("vrelay"), 0o755);
    assert_eq!(mode("install"), 0o755);
    assert_eq!(mode("com.vitruvian.vrelay.plist"), 0o644);
    // What the updater requires of an unpacked release, it finds.
    let unpacked = t.join("unpacked");
    std::fs::create_dir_all(&unpacked).unwrap();
    let ok = Command::new("tar")
        .arg("-xzf")
        .arg(&p.tarball)
        .arg("-C")
        .arg(&unpacked)
        .status()
        .unwrap();
    assert!(ok.success());
    check_unpacked(&unpacked, &v()).unwrap();
    // ... and the installer's --from takes it.
    let inputs = Inputs::from_release_dir(&unpacked.join("vrelay-0.3.1")).unwrap();
    assert!(inputs.vrelay.is_file());
}

#[test]
fn the_plugin_folder_goes_in_only_if_it_exists() {
    let t = test_dir("pkg-plugin");
    let (_, p) = build(&t, true);
    let names = listing(&p.tarball);
    for want in [
        "vrelay-0.3.1/plugin",
        "vrelay-0.3.1/plugin/.claude-plugin/plugin.json",
        "vrelay-0.3.1/plugin/skills/vrelay-setup/SKILL.md",
    ] {
        assert!(
            names.iter().any(|n| n == want),
            "{want} missing from {names:#?}"
        );
    }
}

#[test]
fn the_package_stands_alone() {
    let t = test_dir("pkg-alone");
    let (folder, _) = build(&t, false);
    // The absolute link in the inputs was followed: the copy is a file.
    let extra = folder.join("node_modules/extra.js");
    assert!(
        !std::fs::symlink_metadata(&extra)
            .unwrap()
            .file_type()
            .is_symlink(),
        "still a link"
    );
    assert_eq!(std::fs::read_to_string(extra).unwrap(), "// extra\n");
    // ... and the search binary is the one for this platform.
    assert!(layout::find_rg(&folder.join("node_modules"), &rg_platform().unwrap()).is_ok());
}

#[test]
fn a_package_that_cannot_search_is_not_made() {
    let t = test_dir("pkg-no-rg");
    let i = inputs(&t, false);
    let rg = layout::find_rg(&i.node_modules, &rg_platform().unwrap()).unwrap();
    std::fs::remove_file(rg).unwrap();
    let err = assemble(&i, &v(), &t.join("stage")).unwrap_err();
    assert!(err.contains("search"), "{err}");
}

#[test]
fn the_checksum_file_is_what_the_updater_reads() {
    let t = test_dir("pkg-sum");
    let (_, p) = build(&t, false);
    let text = std::fs::read_to_string(&p.checksum).unwrap();
    assert!(p.checksum.to_string_lossy().ends_with(".tar.gz.sha256"));
    let bytes = std::fs::read(&p.tarball).unwrap();
    assert_eq!(
        text,
        format!("{}  {}\n", sha256_hex(&bytes), tarball_name(&v()))
    );
    assert_eq!(
        parse_checksum(&text, &tarball_name(&v())).unwrap(),
        sha256_hex(&bytes)
    );
    assert_eq!(
        p.tarball.file_name().unwrap(),
        "vrelay-0.3.1-darwin-arm64.tar.gz"
    );
    // The same answer `shasum` gives, where there is one.
    if let Ok(out) = Command::new("shasum")
        .args(["-a", "256"])
        .arg(&p.tarball)
        .output()
    {
        if out.status.success() {
            let theirs = String::from_utf8_lossy(&out.stdout);
            assert_eq!(
                theirs.split_whitespace().next(),
                Some(sha256_hex(&bytes).as_str())
            );
        }
    }
}

#[test]
fn a_folder_already_staged_is_not_overwritten() {
    let t = test_dir("pkg-twice");
    let i = inputs(&t, false);
    assemble(&i, &v(), &t.join("stage")).unwrap();
    assert!(assemble(&i, &v(), &t.join("stage")).is_err());
}

#[test]
fn inputs_come_from_the_runfiles_or_the_error_says_how() {
    let t = test_dir("pkg-runfiles");
    let err = PackageInputs::from_runfiles(&[t.join("nowhere")]).unwrap_err();
    assert!(err.contains("scripts:package"), "{err}");
    let rf = t.join("rf");
    let put = |rel: &str| {
        let p = rf.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "x").unwrap();
    };
    for rel in [
        crate::RUNFILES_VRELAY,
        RUNFILES_INSTALL,
        crate::RUNFILES_PLIST,
        crate::RUNFILES_UPDATE_PLIST,
    ] {
        put(rel);
    }
    fake_package(
        &rf.join(crate::RUNFILES_NODE_MODULES),
        &rg_platform().unwrap(),
    );
    let i = PackageInputs::from_runfiles(std::slice::from_ref(&rf)).unwrap();
    assert_eq!(i.plugin, None, "no connector/plugin yet");
    // Once connector/plugin/ has files, the tarball picks them up.
    put(&format!("{RUNFILES_PLUGIN}/plugin.json"));
    let i = PackageInputs::from_runfiles(&[rf]).unwrap();
    assert_eq!(i.plugin, Some(t.join("rf").join(RUNFILES_PLUGIN)));
}

/// A `codesign` that records its arguments.
fn fake_codesign(t: &Path) -> Tools {
    let bin = t.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let write = |name: &str, body: String| {
        let p = bin.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let log = t.join("calls.log");
    Tools {
        launchctl: bin.join("launchctl"),
        codesign: write("codesign", format!("echo \"codesign $*\" >> {}", log.display())),
        security: write(
            "security",
            "echo '  1) FEDCBA9876543210FEDCBA9876543210FEDCBA98 \"Developer ID Application: Some One (TEAM123456)\"'".into(),
        ),
        plutil: bin.join("plutil"),
    }
}

/// A `codesign` that records its arguments, and (when signing) changes the
/// file the way a signature does, keeping a copy of what it was given.
fn fake_codesign_that_marks(t: &Path) -> Tools {
    let tools = fake_codesign(t);
    let snap = t.join("snapshots");
    std::fs::create_dir_all(&snap).unwrap();
    let body = format!(
        "#!/bin/sh\necho \"codesign $*\" >> {log}\n\
         case \"$1\" in --force) for last; do :; done; cp \"$last\" {snap}/$(basename \"$last\").when-signed; printf SIGNED >> \"$last\" ;; esac\n",
        log = t.join("calls.log").display(),
        snap = snap.display()
    );
    std::fs::write(&tools.codesign, body).unwrap();
    std::fs::set_permissions(&tools.codesign, std::fs::Permissions::from_mode(0o755)).unwrap();
    tools
}

/// A release folder as `package` would hold it before signing: plists as
/// compiled in.
fn release_folder(t: &Path) -> PathBuf {
    let i = inputs(t, false);
    let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
    std::fs::write(
        folder.join("com.vitruvian.vrelay.plist"),
        crate::payload::EMBEDDED_PLIST,
    )
    .unwrap();
    std::fs::write(
        folder.join("com.vitruvian.vrelay.update.plist"),
        crate::payload::EMBEDDED_UPDATE_PLIST,
    )
    .unwrap();
    folder
}

#[test]
fn signing_covers_both_binaries_with_hardened_runtime() {
    let t = test_dir("pkg-sign");
    let folder = release_folder(&t);
    let tools = fake_codesign(&t);
    let who = sign_vrelay(&tools, &folder, Duration::from_millis(1)).unwrap();
    assert_eq!(who, "Developer ID Application: Some One (TEAM123456)");
    sign_install(&tools, &folder, Duration::from_millis(1)).unwrap();
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    let signs: Vec<&str> = calls.lines().filter(|l| l.contains("--force")).collect();
    assert_eq!(signs.len(), 2, "{calls}");
    for (line, bin, ident) in [
        (signs[0], "vrelay-0.3.1/vrelay", "dev.vitruvian.vrelay"),
        (
            signs[1],
            "vrelay-0.3.1/install",
            "dev.vitruvian.vrelay-install",
        ),
    ] {
        assert!(line.ends_with(bin), "{line}");
        for flag in [
            "--options runtime",
            "--timestamp",
            &format!("--identifier {ident} "),
        ] {
            assert!(line.contains(flag), "{flag}: {line}");
        }
    }
    // Each is verified after signing.
    assert_eq!(
        calls.matches("codesign --verify --strict").count(),
        2,
        "{calls}"
    );
}

#[test]
fn vrelay_is_signed_before_it_is_sealed_and_install_after() {
    // A signature changes the file; the seal must hold the hash of vrelay as
    // signed, and install must be signed with the seal already in it.
    let t = test_dir("pkg-order");
    let folder = release_folder(&t);
    let tools = fake_codesign_that_marks(&t);
    let sealed = seal_and_sign(
        &folder,
        Signing::DeveloperId {
            tools: &tools,
            backoff: Duration::from_millis(1),
        },
    )
    .unwrap();
    assert_eq!(
        sealed.signer.as_deref(),
        Some("Developer ID Application: Some One (TEAM123456)")
    );
    let signed_vrelay = std::fs::read(folder.join("vrelay")).unwrap();
    assert!(signed_vrelay.ends_with(b"SIGNED"), "vrelay was not signed");
    assert_eq!(
        sealed.expected.vrelay,
        vitruvian_relay_connector::update::sha256_hex(&signed_vrelay),
        "the seal holds the hash of vrelay before it was signed"
    );
    // What install held when it was signed already had the seal in it.
    let when_signed = std::fs::read(t.join("snapshots/install.when-signed")).unwrap();
    let at = when_signed
        .windows(15)
        .position(|w| w == b"VRELAY-PAYLOAD-")
        .unwrap();
    let slot = &when_signed[at..at + crate::payload::unfilled_slot().len()];
    assert_eq!(
        crate::payload::parse_slot(slot).unwrap(),
        Some(sealed.expected.clone()),
        "install was signed before it was sealed"
    );
    // And the signed vrelay was signed before install was.
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    let forced: Vec<&str> = calls.lines().filter(|l| l.contains("--force")).collect();
    assert!(
        forced[0].ends_with("/vrelay") && forced[1].ends_with("/install"),
        "{calls}"
    );
    // The folder, as it ends up, is accepted by its own seal.
    crate::payload::verify(&folder, &sealed.expected).unwrap();
}

#[test]
fn an_unsigned_package_on_a_mac_resigns_install_ad_hoc_after_the_seal() {
    let t = test_dir("pkg-adhoc-seal");
    let folder = release_folder(&t);
    let tools = fake_codesign_that_marks(&t);
    let sealed = seal_and_sign(&folder, Signing::AdHoc(&tools)).unwrap();
    assert_eq!(sealed.signer, None);
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    assert_eq!(calls.lines().count(), 1, "{calls}");
    assert!(
        calls.contains("--force --sign -") && calls.trim_end().ends_with("/install"),
        "{calls}"
    );
    // vrelay is left as it was (its own signature intact).
    assert!(!std::fs::read(folder.join("vrelay"))
        .unwrap()
        .ends_with(b"SIGNED"));
    let again = seal_and_sign(&release_folder(&test_dir("pkg-leave")), Signing::Leave).unwrap();
    assert_eq!(again.signer, None);
}

#[test]
fn no_identity_means_nothing_is_signed() {
    let t = test_dir("pkg-no-id");
    let folder = release_folder(&t);
    let mut tools = fake_codesign(&t);
    let none = t.join("bin/none");
    std::fs::write(&none, "#!/bin/sh\necho '     0 valid identities found'\n").unwrap();
    std::fs::set_permissions(&none, std::fs::Permissions::from_mode(0o755)).unwrap();
    tools.security = none;
    let err = seal_and_sign(
        &folder,
        Signing::DeveloperId {
            tools: &tools,
            backoff: Duration::from_millis(1),
        },
    )
    .unwrap_err();
    assert!(err.contains("Developer ID Application"), "{err}");
    assert!(!t.join("calls.log").exists());
    // And nothing was sealed either: install still holds its empty slot.
    let bytes = std::fs::read(folder.join("install")).unwrap();
    let at = bytes
        .windows(15)
        .position(|w| w == b"VRELAY-PAYLOAD-")
        .unwrap();
    assert_eq!(
        crate::payload::parse_slot(&bytes[at..at + crate::payload::unfilled_slot().len()]).unwrap(),
        None
    );
}

#[test]
fn the_tarball_holds_an_installer_sealed_with_its_own_payload() {
    let t = test_dir("pkg-sealed");
    let i = inputs(&t, true);
    let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
    // Plists as the installer was built with, as package copies them.
    std::fs::write(
        folder.join("com.vitruvian.vrelay.plist"),
        crate::payload::EMBEDDED_PLIST,
    )
    .unwrap();
    std::fs::write(
        folder.join("com.vitruvian.vrelay.update.plist"),
        crate::payload::EMBEDDED_UPDATE_PLIST,
    )
    .unwrap();
    let before = std::fs::read(folder.join("install")).unwrap();
    let e = crate::payload::seal(&folder).unwrap();
    let after = std::fs::read(folder.join("install")).unwrap();
    assert_ne!(before, after);
    assert_eq!(before.len(), after.len());
    assert!(e.plugin.is_some(), "the plugin folder is sealed too");
    // The unpacked tarball is what was sealed.
    let packaged = pack(&folder, &v(), &t.join("out"), Path::new("tar")).unwrap();
    let un = t.join("un");
    std::fs::create_dir_all(&un).unwrap();
    assert!(Command::new("tar")
        .arg("-xzf")
        .arg(&packaged.tarball)
        .arg("-C")
        .arg(&un)
        .status()
        .unwrap()
        .success());
    crate::payload::verify(&un.join("vrelay-0.3.1"), &e).unwrap();
}

#[test]
fn ad_hoc_resigning_asks_codesign_for_a_dash_identity() {
    let t = test_dir("pkg-adhoc");
    let tools = fake_codesign(&t);
    resign_ad_hoc(&tools, Path::new("/x/install")).unwrap();
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    assert_eq!(calls.trim(), "codesign --force --sign - /x/install");
    let missing = Tools {
        codesign: t.join("bin/nope"),
        ..tools
    };
    assert!(resign_ad_hoc(&missing, Path::new("/x/install")).is_err());
}
