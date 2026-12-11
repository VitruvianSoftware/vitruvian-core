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
use std::os::unix::fs::symlink;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use vitruvian_relay_connector::update::{
    check_unpacked, checksum_name, parse_checksum, sha256_hex, tarball_name,
};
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
        setup_app: None,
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
        // Records its arguments, and keeps a copy of the file given to
        // `--entitlements` as `ent-<last argument's name>` beside the log (the
        // real file is removed once codesign is done with it).
        codesign: write(
            "codesign",
            format!(
                "echo \"codesign $*\" >> {log}\n\
                 prev=''; ent=''; last=''\n\
                 for a in \"$@\"; do\n\
                   if [ \"$prev\" = --entitlements ]; then ent=\"$a\"; fi\n\
                   prev=\"$a\"; last=\"$a\"\n\
                 done\n\
                 if [ -n \"$ent\" ]; then cp \"$ent\" \"{dir}/ent-$(basename \"$last\")\"; fi\n\
                 true",
                log = log.display(),
                dir = t.display()
            ),
        ),
        security: write(
            "security",
            "echo '  1) FEDCBA9876543210FEDCBA9876543210FEDCBA98 \"Developer ID Application: Some One (TEAM123456)\"'".into(),
        ),
        plutil: bin.join("plutil"),
    }
}

/// A `codesign` that records its arguments, and (when signing) changes the
/// file the way a signature does, keeping a copy of what it was given. A
/// bundle gets what codesign gives one: its executable changes, and a
/// `_CodeSignature/CodeResources` appears.
fn fake_codesign_that_marks(t: &Path) -> Tools {
    let tools = fake_codesign(t);
    let snap = t.join("snapshots");
    std::fs::create_dir_all(&snap).unwrap();
    let body = format!(
        "#!/bin/sh\necho \"codesign $*\" >> {log}\n\
         case \"$1\" in --force) for last; do :; done; \
         if [ -d \"$last\" ]; then \
           cp -R \"$last\" \"{snap}/$(basename \"$last\").when-signed\"; \
           mkdir -p \"$last/Contents/_CodeSignature\"; \
           printf SIGNED > \"$last/Contents/_CodeSignature/CodeResources\"; \
           for exe in \"$last\"/Contents/MacOS/*; do printf SIGNED >> \"$exe\"; done; \
         else \
           cp \"$last\" {snap}/$(basename \"$last\").when-signed; printf SIGNED >> \"$last\"; \
         fi ;; esac\n",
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
    // vrelay carries the entitlements; install, which never triggers a
    // prompt, does not.
    assert!(signs[0].contains(" --entitlements "), "{}", signs[0]);
    assert!(!signs[1].contains("--entitlements"), "{}", signs[1]);
    let given = std::fs::read_to_string(t.join("ent-vrelay")).unwrap();
    assert_eq!(given, crate::bundle::ENTITLEMENTS);
    assert!(!t.join("ent-install").exists());
    // The temporary file is gone once signing is done.
    let path = signs[0]
        .split(" --entitlements ")
        .nth(1)
        .and_then(|r| r.split(' ').next())
        .unwrap();
    assert!(!Path::new(path).exists(), "{path} was left behind");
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
    // The app was signed before the seal too: the seal holds the hash of
    // the app as signed (its signature included).
    let app = folder.join(crate::bundle::APP_NAME);
    assert_eq!(
        std::fs::read(app.join("Contents/_CodeSignature/CodeResources")).unwrap(),
        b"SIGNED",
        "the app was not signed"
    );
    assert_eq!(
        sealed.expected.app,
        crate::payload::tree_hash(&app).unwrap(),
        "the seal holds the hash of the app before it was signed"
    );
    // What was signed as the app was a complete bundle around vrelay's code.
    assert!(
        std::fs::read(
            t.join("snapshots/Vitruvian Desktop Relay.app.when-signed/Contents/MacOS/vrelay")
        )
        .unwrap()
        .starts_with(b"#!/bin/sh\necho vrelay\n"),
        "the app's executable is not vrelay"
    );
    // vrelay, then the app, then install, each once.
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    let forced: Vec<&str> = calls.lines().filter(|l| l.contains("--force")).collect();
    assert_eq!(forced.len(), 3, "{calls}");
    assert!(
        forced[0].ends_with("/vrelay")
            && forced[1].ends_with("/Vitruvian Desktop Relay.app")
            && forced[2].ends_with("/install"),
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
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 2, "{calls}");
    // The app first (its hash, as signed, goes in the seal), install last.
    assert!(
        lines[0].contains("--force --sign -") && lines[0].ends_with("/Vitruvian Desktop Relay.app"),
        "{calls}"
    );
    assert!(
        lines[1].contains("--force --sign -") && lines[1].ends_with("/install"),
        "{calls}"
    );
    let app = folder.join(crate::bundle::APP_NAME);
    assert_eq!(
        sealed.expected.app,
        crate::payload::tree_hash(&app).unwrap()
    );
    assert!(app.join("Contents/_CodeSignature/CodeResources").is_file());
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

// ---- The tarball is plain ustar: only files, folders and symlinks -------------

/// The first character of each mode in `tar -tvzf`: `-` file, `d` folder, `l`
/// symlink, anything else is a type the updater refuses.
fn entry_kinds(tarball: &Path) -> std::collections::BTreeSet<char> {
    let out = Command::new("tar")
        .arg("-tvzf")
        .arg(tarball)
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| l.chars().next().unwrap())
        .collect()
}

#[test]
fn the_tarball_holds_only_files_folders_and_symlinks_in_plain_ustar() {
    let t = test_dir("pkg-ustar");
    let (_, p) = build(&t, true);
    assert_eq!(
        entry_kinds(&p.tarball),
        ['-', 'd', 'l'].into_iter().collect()
    );
    // Every header says ustar, and none is a PAX or GNU extension.
    let raw = Command::new("/usr/bin/gzip")
        .arg("-dc")
        .arg(&p.tarball)
        .output()
        .unwrap()
        .stdout;
    let mut at = 0;
    let mut headers = 0;
    while at + 512 <= raw.len() && raw[at..at + 512].iter().any(|b| *b != 0) {
        let h = &raw[at..at + 512];
        assert_eq!(&h[257..265], b"ustar\x0000", "header {headers}");
        assert!(
            matches!(h[156], b'0' | 0 | b'5' | b'2'),
            "type {:?}",
            h[156] as char
        );
        let size = usize::from_str_radix(
            std::str::from_utf8(&h[124..135])
                .unwrap()
                .trim_matches(|c| c == '\0' || c == ' '),
            8,
        )
        .unwrap();
        at += 512 + size.div_ceil(512) * 512;
        headers += 1;
    }
    assert!(headers > 10, "{headers}");
    // And the updater's own reader takes it, with every entry counted.
    let said = vitruvian_relay_connector::tarcheck::inspect_file(
        &p.tarball,
        &vitruvian_relay_connector::tarcheck::LIMITS,
        "vrelay-0.3.1",
    )
    .unwrap();
    assert_eq!(said.entries as usize, headers);
}

#[test]
fn a_path_ustar_cannot_hold_fails_the_build_and_leaves_no_tarball() {
    let t = test_dir("pkg-ustar-long-path");
    let i = inputs(&t, false);
    // 4 x 80 characters below node_modules: past ustar's 255 for the whole path.
    let mut deep = i.node_modules.clone();
    for k in 0..4 {
        deep = deep.join(format!("{}{k}", "d".repeat(79)));
    }
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("index.js"), "x").unwrap();
    let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
    let err = pack(&folder, &v(), &t.join("out"), Path::new("tar")).unwrap_err();
    assert!(
        err.contains("ustar") || err.contains("holds") || err.contains("not one the updater"),
        "{err}"
    );
    assert!(!t.join("out").join(tarball_name(&v())).exists());
    assert!(!t.join("out").join(checksum_name(&v())).exists());
}

/// Every symlink under `dir`: its path and target.
fn all_links(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let m = std::fs::symlink_metadata(&p).unwrap();
        if m.file_type().is_symlink() {
            out.push((
                p.clone(),
                std::fs::read_link(&p)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            ));
        } else if m.is_dir() {
            out.extend(all_links(&p));
        }
    }
    out
}

/// Two store folders with names as long as the real ones (the longest real
/// target is 124 bytes), linked to each other the way pnpm links them.
fn add_long_store_links(nm: &Path) {
    let a = "micromark-util-decode-numeric-character-reference@2.0.1";
    let b = "mdast-util-from-markdown@2.1.0";
    let pkg = "micromark-util-decode-numeric-character-reference";
    let store = nm.join(".aspect_rules_js");
    std::fs::create_dir_all(store.join(a).join("node_modules").join(pkg)).unwrap();
    std::fs::write(
        store
            .join(a)
            .join("node_modules")
            .join(pkg)
            .join("index.js"),
        "decode\n",
    )
    .unwrap();
    std::fs::create_dir_all(store.join(b).join("node_modules")).unwrap();
    symlink(
        format!("../../{a}/node_modules/{pkg}"),
        store.join(b).join("node_modules").join(pkg),
    )
    .unwrap();
    // A link in a third place that names the same long folder.
    std::fs::create_dir_all(store.join("short@1.0.0/node_modules")).unwrap();
    symlink(
        format!("../../{a}/node_modules/{pkg}"),
        store.join("short@1.0.0/node_modules").join(pkg),
    )
    .unwrap();
}

#[test]
fn store_folders_with_long_names_are_shortened_so_the_package_fits_ustar() {
    let t = test_dir("pkg-store-links");
    let i = inputs(&t, false);
    add_long_store_links(&i.node_modules);
    let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
    let nm = folder.join("node_modules");
    // Every target fits a ustar header now.
    let links = all_links(&nm);
    assert!(links.len() > 4);
    for (l, target) in &links {
        assert!(target.len() <= USTAR_LINK_MAX, "{}: {target}", l.display());
    }
    // The long-named folder was renamed (to a short name that is a function of
    // the old one), and the short ones were not.
    let store: Vec<String> = std::fs::read_dir(nm.join(".aspect_rules_js"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        !store.iter().any(|n| n.starts_with("micromark-util")),
        "{store:?}"
    );
    assert!(
        store.iter().any(|n| n.starts_with("s-") && n.len() == 14),
        "{store:?}"
    );
    assert!(store.contains(&"short@1.0.0".to_string()), "{store:?}");
    // Both links still reach the same package, and its file, by the same route.
    let pkg = "micromark-util-decode-numeric-character-reference";
    for from in ["mdast-util-from-markdown@2.1.0", "short@1.0.0"] {
        let via = nm
            .join(".aspect_rules_js")
            .join(from)
            .join("node_modules")
            .join(pkg)
            .join("index.js");
        assert_eq!(std::fs::read_to_string(&via).unwrap(), "decode\n", "{from}");
    }
    // The package that has to be found still is, as Node looks.
    assert!(layout::find_rg(&nm, &rg_platform().unwrap()).is_ok());
    assert!(nm.join(layout::DC_PACKAGE).join(layout::DC_ENTRY).is_file());
    // It is a function of the names: the same inputs give the same tree.
    let t2 = test_dir("pkg-store-links-again");
    let i2 = inputs(&t2, false);
    add_long_store_links(&i2.node_modules);
    let folder2 = assemble(&i2, &v(), &t2.join("stage")).unwrap();
    assert_eq!(
        crate::payload::tree_hash(&nm).unwrap(),
        crate::payload::tree_hash(&folder2.join("node_modules")).unwrap()
    );
    // And it packs as plain ustar, which it did not before.
    let packaged = pack(&folder, &v(), &t.join("out"), Path::new("tar")).unwrap();
    assert!(packaged.tarball.is_file());
}

#[test]
fn a_package_that_links_to_itself_is_shortened_without_losing_the_link() {
    // The link lives inside the folder that is renamed and names it: its path
    // moves with the folder, and it has to be rewritten at the new place.
    let t = test_dir("pkg-store-self-link");
    let i = inputs(&t, false);
    let a = "micromark-util-decode-numeric-character-reference@2.0.1";
    let pkg = "micromark-util-decode-numeric-character-reference";
    let store = i.node_modules.join(".aspect_rules_js");
    std::fs::create_dir_all(store.join(a).join("node_modules").join(pkg)).unwrap();
    std::fs::write(
        store
            .join(a)
            .join("node_modules")
            .join(pkg)
            .join("index.js"),
        "self\n",
    )
    .unwrap();
    symlink(
        format!("../../{a}/node_modules/{pkg}"),
        store.join(a).join("node_modules").join("again"),
    )
    .unwrap();
    let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
    let nm = folder.join("node_modules").join(".aspect_rules_js");
    let alias = format!(
        "s-{}",
        &vitruvian_relay_connector::update::sha256_hex(a.as_bytes())[..12]
    );
    assert!(nm.join(&alias).is_dir());
    assert!(!nm.join(a).exists());
    let via = nm.join(&alias).join("node_modules/again/index.js");
    assert_eq!(std::fs::read_to_string(via).unwrap(), "self\n");
}

#[test]
fn which_store_folder_is_shortened_does_not_depend_on_the_order_links_are_listed() {
    let a = "a".repeat(60) + "@1.0.0";
    let b = "b".repeat(70) + "@1.0.0";
    let stores: std::collections::HashSet<String> = [a.clone(), b.clone()].into_iter().collect();
    let long = |s: &str| PathBuf::from(format!("../../{s}/node_modules/{}", "x".repeat(40)));
    // The first link by path names A, the second names B.
    let l1 = (PathBuf::from("nm/a-link"), long(&a));
    let l2 = (PathBuf::from("nm/b-link"), long(&b));
    let forward = next_store_rename(&[l1.clone(), l2.clone()], &stores).unwrap();
    let reversed = next_store_rename(&[l2.clone(), l1.clone()], &stores).unwrap();
    assert_eq!(forward, Some(a.clone()));
    assert_eq!(forward, reversed);
    // One link naming two folders: the longer one; equal ones, the smaller name.
    let both = (
        PathBuf::from("nm/both"),
        PathBuf::from(format!("../../{a}/node_modules/../../{b}/node_modules/x")),
    );
    assert_eq!(
        next_store_rename(&[both], &stores).unwrap(),
        Some(b.clone())
    );
    let c = "c".repeat(60) + "@1.0.0";
    let stores: std::collections::HashSet<String> = [a.clone(), c.clone()].into_iter().collect();
    let tie = (
        PathBuf::from("nm/tie"),
        PathBuf::from(format!("../../{c}/node_modules/../../{a}/node_modules/x")),
    );
    assert_eq!(next_store_rename(&[tie], &stores).unwrap(), Some(a));
    // Nothing too long: nothing to do.
    let short = (PathBuf::from("nm/s"), PathBuf::from("../x"));
    assert_eq!(next_store_rename(&[short], &stores).unwrap(), None);
}

#[test]
fn an_alias_that_is_already_a_store_folder_is_refused_not_overwritten() {
    let t = test_dir("pkg-store-alias-taken");
    let i = inputs(&t, false);
    add_long_store_links(&i.node_modules);
    // The folder the long one would be renamed to is there already.
    let a = "micromark-util-decode-numeric-character-reference@2.0.1";
    let alias = format!(
        "s-{}",
        &vitruvian_relay_connector::update::sha256_hex(a.as_bytes())[..12]
    );
    std::fs::create_dir_all(i.node_modules.join(".aspect_rules_js").join(&alias)).unwrap();
    let err = assemble(&i, &v(), &t.join("stage")).unwrap_err();
    assert!(
        err.contains(&alias) && err.contains("already taken"),
        "{err}"
    );
}

#[test]
fn a_link_that_no_store_rename_can_shorten_fails_the_build() {
    let t = test_dir("pkg-ustar-long-link");
    let i = inputs(&t, false);
    let target = (0..30)
        .map(|k| format!("dir{k}"))
        .collect::<Vec<_>>()
        .join("/");
    assert!(target.len() > USTAR_LINK_MAX);
    symlink(&target, i.node_modules.join("longlink")).unwrap();
    let err = assemble(&i, &v(), &t.join("stage")).unwrap_err();
    assert!(
        err.contains("over what a ustar header holds") && err.contains("longlink"),
        "{err}"
    );
}

#[test]
fn pack_itself_refuses_a_link_ustar_cannot_hold_and_leaves_no_tarball() {
    // The same, past assemble (something put it there after): `tar` only
    // warns and leaves the entry out, and pack turns that into the error.
    let t = test_dir("pkg-ustar-long-link-pack");
    let i = inputs(&t, false);
    let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
    let target = (0..30)
        .map(|k| format!("dir{k}"))
        .collect::<Vec<_>>()
        .join("/");
    symlink(&target, folder.join("node_modules/longlink")).unwrap();
    let err = pack(&folder, &v(), &t.join("out"), Path::new("tar")).unwrap_err();
    assert!(err.contains("plain ustar"), "{err}");
    assert!(!t.join("out").join(tarball_name(&v())).exists());
}

#[test]
fn a_tar_that_exits_zero_with_an_entry_missing_is_caught_by_the_count() {
    // A stand-in `tar` that writes the real archive and exits 0 in silence, but
    // after it the folder holds one more entry than the archive does (what a
    // tar that drops what it cannot hold looks like from outside).
    let t = test_dir("pkg-tar-drops");
    let (folder, _) = build(&t, false);
    let stand_in = t.join("tar-that-drops");
    std::fs::write(
        &stand_in,
        format!(
            "#!/bin/sh\ntar \"$@\" || exit $?\nprintf late > {}/added-after\n",
            folder.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).unwrap();
    let err = pack(&folder, &v(), &t.join("out2"), &stand_in).unwrap_err();
    assert!(err.contains("tar left some out"), "{err}");
    assert!(!t.join("out2").join(tarball_name(&v())).exists());
}

// ---- Vitruvian Desktop Relay.app in the release --------------------------------------

#[test]
fn assemble_places_app_and_bare_vrelay() {
    let t = test_dir("pkg-app");
    let i = inputs(&t, true);
    let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
    // The bare vrelay stays, a plain file: updaters up to 0.1.5 look for it.
    let bare = folder.join("vrelay");
    assert!(std::fs::symlink_metadata(&bare)
        .unwrap()
        .file_type()
        .is_file());
    // The app beside it, around the same bytes (before anything is signed).
    let app = folder.join(crate::bundle::APP_NAME);
    assert!(std::fs::symlink_metadata(&app).unwrap().is_dir());
    let exe = crate::bundle::app_executable(&app);
    assert!(std::fs::symlink_metadata(&exe)
        .unwrap()
        .file_type()
        .is_file());
    assert_eq!(
        std::fs::read(&exe).unwrap(),
        std::fs::read(&i.vrelay).unwrap()
    );
    assert_eq!(std::fs::read(&exe).unwrap(), std::fs::read(&bare).unwrap());
    assert_eq!(
        std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(
        std::fs::read_to_string(app.join("Contents/Info.plist")).unwrap(),
        crate::bundle::render_info_plist("0.3.1")
    );
    // And everything else that was there before.
    for f in [
        "install",
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
    ] {
        assert!(folder.join(f).is_file(), "{f}");
    }
    for d in ["node_modules", "plugin"] {
        assert!(folder.join(d).is_dir(), "{d}");
    }
    // The listing of the packed tarball has the app's files.
    let p = pack(&folder, &v(), &t.join("out"), Path::new("tar")).unwrap();
    let names = listing(&p.tarball);
    for want in [
        "vrelay-0.3.1/Vitruvian Desktop Relay.app",
        "vrelay-0.3.1/Vitruvian Desktop Relay.app/Contents",
        "vrelay-0.3.1/Vitruvian Desktop Relay.app/Contents/Info.plist",
        "vrelay-0.3.1/Vitruvian Desktop Relay.app/Contents/PkgInfo",
        "vrelay-0.3.1/Vitruvian Desktop Relay.app/Contents/MacOS",
        "vrelay-0.3.1/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay",
        "vrelay-0.3.1/Vitruvian Desktop Relay.app/Contents/Resources",
        "vrelay-0.3.1/Vitruvian Desktop Relay.app/Contents/Resources/AppIcon.icns",
    ] {
        assert!(
            names.iter().any(|n| n == want),
            "{want} missing from {names:#?}"
        );
    }
}

/// `check_unpacked` as vrelay 0.1.5 shipped it (src/update.rs at 7184330e8),
/// copied here so that it cannot change: an updater already installed runs
/// this against the next release, so a release must keep passing it.
fn check_unpacked_v015(dir: &Path, v: &Version) -> vitruvian_relay_connector::Result<PathBuf> {
    use vitruvian_relay_connector::update::folder_name;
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
    Ok(folder)
}

#[test]
fn new_release_passes_old_updater_checks() {
    let t = test_dir("pkg-old-updater");
    let folder = release_folder(&t);
    let tools = fake_codesign_that_marks(&t);
    seal_and_sign(
        &folder,
        Signing::DeveloperId {
            tools: &tools,
            backoff: Duration::from_millis(1),
        },
    )
    .unwrap();
    let p = pack(&folder, &v(), &t.join("out"), Path::new("tar")).unwrap();
    // The updater's reader accepts the tarball, the app's names included.
    let top = vitruvian_relay_connector::update::folder_name(&v());
    let said = vitruvian_relay_connector::tarcheck::inspect_file(
        &p.tarball,
        &vitruvian_relay_connector::tarcheck::LIMITS,
        &top,
    )
    .unwrap();
    assert_eq!(said.entries as usize, listing(&p.tarball).len());
    // Unpacked the way the updater unpacks it, 0.1.5's rules accept it ...
    let unpacked = t.join("unpacked");
    std::fs::create_dir_all(&unpacked).unwrap();
    vitruvian_relay_connector::tarcheck::unpack_file(
        &p.tarball,
        &unpacked,
        &vitruvian_relay_connector::tarcheck::LIMITS,
        &top,
    )
    .unwrap();
    let old = check_unpacked_v015(&unpacked, &v()).unwrap();
    assert_eq!(old, unpacked.join(&top));
    // ... and so do today's.
    assert_eq!(check_unpacked(&unpacked, &v()).unwrap(), old);
    // What 0.1.5 then checks the signature of is the signed bare vrelay.
    assert!(std::fs::read(old.join("vrelay"))
        .unwrap()
        .ends_with(b"SIGNED"));
}

#[test]
fn sign_app_signs_the_bundle_with_hardened_runtime_and_verifies_it() {
    let t = test_dir("pkg-sign-app");
    let folder = release_folder(&t);
    let tools = fake_codesign(&t);
    let who = sign_app(&tools, &folder, Duration::from_millis(1)).unwrap();
    assert_eq!(who, "Developer ID Application: Some One (TEAM123456)");
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 2, "{calls}");
    // The entitlements file is a temporary one, so its path is cut out.
    let (before, after) = lines[0]
        .split_once(" --entitlements ")
        .unwrap_or_else(|| panic!("no --entitlements: {}", lines[0]));
    assert_eq!(
        before,
        "codesign --force --strip-disallowed-xattrs --options runtime --timestamp"
    );
    let (ent_path, rest) = after.split_once(' ').unwrap();
    assert!(ent_path.ends_with("/vrelay.entitlements"), "{ent_path}");
    assert_eq!(
        rest,
        format!(
            "--sign FEDCBA9876543210FEDCBA9876543210FEDCBA98 {}",
            folder.join("Vitruvian Desktop Relay.app").display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(t.join("ent-Vitruvian Desktop Relay.app")).unwrap(),
        crate::bundle::ENTITLEMENTS
    );
    assert_eq!(
        lines[1],
        format!(
            "codesign --verify --strict {}",
            folder.join("Vitruvian Desktop Relay.app").display()
        )
    );
}

#[test]
fn the_entitlements_are_hardened_runtime_resource_access_only() {
    let e = crate::bundle::ENTITLEMENTS;
    for key in [
        "com.apple.security.automation.apple-events",
        "com.apple.security.device.camera",
        "com.apple.security.device.audio-input",
        "com.apple.security.personal-information.addressbook",
        "com.apple.security.personal-information.calendars",
        "com.apple.security.personal-information.location",
        "com.apple.security.personal-information.photos-library",
    ] {
        let after = e
            .split(&format!("<key>{key}</key>"))
            .nth(1)
            .unwrap_or_else(|| panic!("no {key}"));
        assert!(after.trim_start().starts_with("<true/>"), "{key}");
    }
    // Nothing else: no sandbox, and no code-signing exceptions.
    assert!(!e.contains("com.apple.security.app-sandbox"));
    assert!(!e.contains("com.apple.security.cs."));
    assert_eq!(e.matches("<key>").count(), 7, "{e}");
    assert_eq!(e.matches("<true/>").count(), 7, "{e}");
}

/// `codesign` parses entitlements with a strict XML reader that rejects
/// `--` inside a comment ("AMFIUnserializeXML: syntax error"), although
/// `plutil -lint` accepts it. A comment mentioning `codesign --entitlements`
/// broke the first real signed build this way.
#[test]
fn the_entitlements_comments_hold_no_double_hyphen() {
    let mut rest = crate::bundle::ENTITLEMENTS;
    while let Some(start) = rest.find("<!--") {
        let body = &rest[start + 4..];
        let end = body.find("-->").expect("an unclosed comment");
        assert!(
            !body[..end].contains("--"),
            "`--` inside a comment: {}",
            &body[..end]
        );
        rest = &body[end + 3..];
    }
}

#[test]
fn sign_app_tries_three_times_then_gives_up() {
    let t = test_dir("pkg-sign-app-retry");
    let folder = release_folder(&t);
    let tools = fake_codesign(&t);
    std::fs::write(
        &tools.codesign,
        format!(
            "#!/bin/sh\necho \"codesign $*\" >> {}\necho 'timestamp service unavailable' >&2\nexit 1\n",
            t.join("calls.log").display()
        ),
    )
    .unwrap();
    let err = sign_app(&tools, &folder, Duration::from_millis(1)).unwrap_err();
    assert!(
        err.contains("3 times") && err.contains("timestamp service unavailable"),
        "{err}"
    );
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    assert_eq!(calls.lines().count(), 3, "{calls}");
    assert!(!calls.contains("--verify"), "{calls}");
}

#[test]
fn the_updater_looks_for_the_app_by_the_name_the_package_gives_it() {
    assert_eq!(
        crate::bundle::APP_NAME,
        vitruvian_relay_connector::update::RELEASE_APP
    );
}

#[test]
fn vrelay_permissions_looks_for_the_app_where_the_installer_puts_it() {
    for home in ["/Users/me", "/Users/someone else", "/private/var/home"] {
        let home = Path::new(home);
        assert_eq!(
            vitruvian_relay_connector::permissions::app_path(home),
            crate::Paths::for_home(home).app,
            "{}",
            home.display()
        );
    }
}

// ---- The setup app inside the app --------------------------------------------------

/// `release_folder`, with the setup app (an arm64 one) in the app.
fn release_folder_with_setup(t: &Path) -> PathBuf {
    let mut i = inputs(t, false);
    i.setup_app = Some(layout::fake_setup_app(&t.join("setup-src"), "arm64"));
    let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
    for (name, text) in [
        ("com.vitruvian.vrelay.plist", crate::payload::EMBEDDED_PLIST),
        (
            "com.vitruvian.vrelay.update.plist",
            crate::payload::EMBEDDED_UPDATE_PLIST,
        ),
    ] {
        std::fs::write(folder.join(name), text).unwrap();
    }
    folder
}

const NESTED: &str =
    "Vitruvian Desktop Relay.app/Contents/Helpers/Vitruvian Desktop Relay Setup.app";

#[test]
fn assemble_puts_the_setup_app_in_the_app_from_a_folder_or_a_zip() {
    for (name, zip) in [("pkg-setup-dir", false), ("pkg-setup-zip", true)] {
        let t = test_dir(name);
        let mut i = inputs(&t, false);
        i.setup_app = Some(if zip {
            crate::bundle_tests::fake_setup_zip(&t.join("setup-src"), "arm64")
        } else {
            layout::fake_setup_app(&t.join("setup-src"), "arm64")
        });
        let folder = assemble(&i, &v(), &t.join("stage")).unwrap();
        let exe = folder
            .join(NESTED)
            .join("Contents/MacOS/VitruvianDesktopRelaySetup");
        assert!(exe.is_file(), "{name}: {}", exe.display());
        assert_eq!(
            std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
            0o755
        );
        // The rest of the folder is what it was.
        for f in ["vrelay", "install"] {
            assert!(folder.join(f).is_file(), "{f}");
        }
        assert_eq!(
            std::fs::read(folder.join("Vitruvian Desktop Relay.app/Contents/MacOS/vrelay"))
                .unwrap(),
            std::fs::read(&i.vrelay).unwrap()
        );
    }
}

#[test]
fn the_tarball_holds_the_setup_app_when_given_and_is_otherwise_unchanged() {
    let t = test_dir("pkg-setup-tarball");
    // Without it: the same listing as before this existed.
    let (_, without) = build(&t.join("without"), false);
    let before = listing(&without.tarball);
    assert!(!before.iter().any(|n| n.contains("Helpers")), "{before:#?}");
    // With it: the same entries, plus the nested app's, and nothing else.
    let with_t = t.join("with");
    let mut i = inputs(&with_t, false);
    i.setup_app = Some(layout::fake_setup_app(&with_t.join("setup-src"), "arm64"));
    let folder = assemble(&i, &v(), &with_t.join("stage")).unwrap();
    let with = pack(&folder, &v(), &with_t.join("out"), Path::new("tar")).unwrap();
    let after = listing(&with.tarball);
    let extra: Vec<&String> = after.iter().filter(|n| !before.contains(n)).collect();
    let base = format!("vrelay-0.3.1/{NESTED}");
    let mut want: Vec<String> = [
        "vrelay-0.3.1/Vitruvian Desktop Relay.app/Contents/Helpers".to_string(),
        base.clone(),
        format!("{base}/Contents"),
        format!("{base}/Contents/Info.plist"),
        format!("{base}/Contents/MacOS"),
        format!("{base}/Contents/MacOS/VitruvianDesktopRelaySetup"),
        format!("{base}/Contents/Resources"),
        format!("{base}/Contents/Resources/AppIcon.icns"),
    ]
    .into();
    want.sort();
    let mut extra: Vec<String> = extra.into_iter().cloned().collect();
    extra.sort();
    assert_eq!(extra, want);
    assert!(
        before.iter().all(|n| after.contains(n)),
        "an entry went missing"
    );
    // What the updater requires of an unpacked release, both find (pack
    // already read the tarball with the updater's own reader).
    for (tarball, name) in [(&without.tarball, "without"), (&with.tarball, "with")] {
        let unpacked = t.join(format!("unpacked-{name}"));
        std::fs::create_dir_all(&unpacked).unwrap();
        assert!(Command::new("tar")
            .arg("-xzf")
            .arg(tarball)
            .arg("-C")
            .arg(&unpacked)
            .status()
            .unwrap()
            .success());
        let folder = check_unpacked(&unpacked, &v()).unwrap();
        let inputs = Inputs::from_release_dir(&folder).unwrap();
        assert!(inputs.vrelay.is_file(), "{name}");
        assert_eq!(
            folder.join(NESTED).is_dir(),
            name == "with",
            "{name}: {}",
            folder.display()
        );
    }
}

#[test]
fn the_setup_app_is_signed_before_the_app_and_the_app_before_the_seal() {
    let t = test_dir("pkg-setup-order");
    let folder = release_folder_with_setup(&t);
    let tools = fake_codesign_that_marks(&t);
    let sealed = seal_and_sign(
        &folder,
        Signing::DeveloperId {
            tools: &tools,
            backoff: Duration::from_millis(1),
        },
    )
    .unwrap();
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    let forced: Vec<&str> = calls.lines().filter(|l| l.contains("--force")).collect();
    assert_eq!(forced.len(), 4, "{calls}");
    let nested = folder.join(NESTED);
    assert!(forced[0].ends_with("/vrelay"), "{calls}");
    assert!(
        forced[1].ends_with(&nested.display().to_string()),
        "the setup app is not second: {calls}"
    );
    assert!(
        forced[2].ends_with("/Vitruvian Desktop Relay.app"),
        "{calls}"
    );
    assert!(forced[3].ends_with("/install"), "{calls}");
    // Hardened runtime and a timestamp, its own identifier, and no
    // entitlements (the app and vrelay carry them, this one asks for nothing).
    for flag in [
        "--options runtime",
        "--timestamp",
        "--identifier dev.vitruvian.vrelay.setup ",
        "--sign FEDCBA9876543210FEDCBA9876543210FEDCBA98",
    ] {
        assert!(forced[1].contains(flag), "{flag}: {}", forced[1]);
    }
    assert!(!forced[1].contains("--entitlements"), "{}", forced[1]);
    assert!(forced[2].contains(" --entitlements "), "{}", forced[2]);
    // The app is sealed as a bundle under its own Info.plist identifier.
    assert!(!forced[2].contains("--identifier"), "{}", forced[2]);
    assert!(!t.join("ent-Vitruvian Desktop Relay Setup.app").exists());
    // The nested app is verified right after it is signed, before the app.
    let at = |needle: &str| {
        calls
            .find(needle)
            .unwrap_or_else(|| panic!("{needle}: {calls}"))
    };
    let verify_nested = at(&format!("codesign --verify --strict {}", nested.display()));
    assert!(
        at(forced[1]) < verify_nested && verify_nested < at(forced[2]),
        "{calls}"
    );
    // The app was signed with the nested app already signed inside it ...
    assert_eq!(
        std::fs::read(
            t.join("snapshots/Vitruvian Desktop Relay.app.when-signed")
                .join("Contents/Helpers/Vitruvian Desktop Relay Setup.app/Contents/_CodeSignature/CodeResources")
        )
        .unwrap(),
        b"SIGNED",
        "the setup app was not signed when the app was"
    );
    // ... and the nested app was signed before the app's own signature existed.
    assert!(!t
        .join("snapshots/Vitruvian Desktop Relay Setup.app.when-signed/Contents/Helpers")
        .exists());
    // The seal's hash of the app covers the signed nested app.
    let app = folder.join(crate::bundle::APP_NAME);
    assert_eq!(
        sealed.expected.app,
        crate::payload::tree_hash(&app).unwrap()
    );
    assert!(std::fs::read(crate::bundle::setup_executable(&app))
        .unwrap()
        .ends_with(b"SIGNED"));
    crate::payload::verify(&folder, &sealed.expected).unwrap();
    // A byte of the nested app changes after sealing: the seal refuses it.
    let exe = crate::bundle::setup_executable(&app);
    let mut bytes = std::fs::read(&exe).unwrap();
    bytes[0] ^= 1;
    std::fs::write(&exe, bytes).unwrap();
    assert!(crate::payload::verify(&folder, &sealed.expected).is_err());
}

#[test]
fn sign_setup_app_signs_only_the_nested_app_and_does_nothing_without_one() {
    let t = test_dir("pkg-sign-setup");
    let folder = release_folder_with_setup(&t);
    let tools = fake_codesign(&t);
    let who = sign_setup_app(&tools, &folder, Duration::from_millis(1)).unwrap();
    assert_eq!(
        who.as_deref(),
        Some("Developer ID Application: Some One (TEAM123456)")
    );
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 2, "{calls}");
    assert_eq!(
        lines[0],
        format!(
            "codesign --force --strip-disallowed-xattrs --options runtime --timestamp \
             --identifier dev.vitruvian.vrelay.setup \
             --sign FEDCBA9876543210FEDCBA9876543210FEDCBA98 {}",
            folder.join(NESTED).display()
        )
    );
    assert_eq!(
        lines[1],
        format!(
            "codesign --verify --strict {}",
            folder.join(NESTED).display()
        )
    );
    // A package without the setup app: nothing to sign, nothing asked of the keychain.
    let t2 = test_dir("pkg-sign-setup-none");
    let plain = release_folder(&t2);
    let tools2 = fake_codesign(&t2);
    assert_eq!(
        sign_setup_app(&tools2, &plain, Duration::from_millis(1)).unwrap(),
        None
    );
    assert!(!t2.join("calls.log").exists());
}

#[test]
fn an_unsigned_package_with_the_setup_app_signs_it_ad_hoc_first() {
    let t = test_dir("pkg-setup-adhoc");
    let folder = release_folder_with_setup(&t);
    let tools = fake_codesign_that_marks(&t);
    let sealed = seal_and_sign(&folder, Signing::AdHoc(&tools)).unwrap();
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 3, "{calls}");
    for (line, end) in [
        (lines[0], "/Vitruvian Desktop Relay Setup.app"),
        (lines[1], "/Vitruvian Desktop Relay.app"),
        (lines[2], "/install"),
    ] {
        assert!(
            line.contains("--force --sign - ") && line.ends_with(end),
            "{end}: {calls}"
        );
    }
    let app = folder.join(crate::bundle::APP_NAME);
    assert_eq!(
        sealed.expected.app,
        crate::payload::tree_hash(&app).unwrap()
    );
    assert!(crate::bundle::setup_app_path(&app)
        .join("Contents/_CodeSignature/CodeResources")
        .is_file());
}

#[test]
fn leaving_a_package_unsigned_leaves_the_setup_app_alone_too() {
    let t = test_dir("pkg-setup-leave");
    let folder = release_folder_with_setup(&t);
    let before = crate::payload::tree_hash(&folder.join(crate::bundle::APP_NAME)).unwrap();
    let sealed = seal_and_sign(&folder, Signing::Leave).unwrap();
    // The seal covers the nested app as it came.
    assert_eq!(sealed.expected.app, before);
    crate::payload::verify(&folder, &sealed.expected).unwrap();
}

#[test]
fn the_arm64_check_covers_the_setup_executable() {
    let t = test_dir("pkg-arm64");
    let folder = release_folder_with_setup(&t);
    let put = |p: PathBuf, cpu: &str| std::fs::write(p, layout::macho(cpu)).unwrap();
    let app = folder.join(crate::bundle::APP_NAME);
    let all_arm64 = || {
        put(folder.join("vrelay"), "arm64");
        put(folder.join("install"), "arm64");
        put(crate::bundle::app_executable(&app), "arm64");
        put(crate::bundle::setup_executable(&app), "arm64");
    };
    all_arm64();
    check_arm64(&folder).unwrap();
    // Each one, wrong in turn, is named.
    for (what, path) in [
        ("vrelay", folder.join("vrelay")),
        ("install", folder.join("install")),
        (
            "Vitruvian Desktop Relay.app/Contents/MacOS/vrelay",
            crate::bundle::app_executable(&app),
        ),
        (
            "Vitruvian Desktop Relay Setup.app/Contents/MacOS/VitruvianDesktopRelaySetup",
            crate::bundle::setup_executable(&app),
        ),
    ] {
        all_arm64();
        put(path, "x86_64");
        let err = check_arm64(&folder).unwrap_err();
        assert!(
            err.contains(what) && err.contains("x86_64, not arm64"),
            "{what}: {err}"
        );
    }
    // Without the setup app, its executable is not asked for.
    all_arm64();
    std::fs::remove_dir_all(app.join("Contents/Helpers")).unwrap();
    check_arm64(&folder).unwrap();
}

#[test]
fn the_installer_checks_the_setup_app_inside_a_release_like_the_app() {
    let t = test_dir("pkg-verify-setup");
    let folder = release_folder_with_setup(&t);
    let tools = fake_codesign(&t);
    let app = folder.join(crate::bundle::APP_NAME);
    crate::verify_prebuilt_app(&tools, &app, "TEAM123456").unwrap();
    let calls = std::fs::read_to_string(t.join("calls.log")).unwrap();
    let requirement =
        vitruvian_relay_connector::update::developer_id_requirement("TEAM123456").unwrap();
    for checked in [app.clone(), crate::bundle::setup_app_path(&app)] {
        assert!(
            calls.contains(&format!(
                "codesign --verify --strict -R={requirement} {}\n",
                checked.display()
            )),
            "{calls}"
        );
    }
    // Without one, only the app is checked, as before.
    let t2 = test_dir("pkg-verify-nosetup");
    let plain = release_folder(&t2);
    let tools2 = fake_codesign(&t2);
    crate::verify_prebuilt_app(&tools2, &plain.join(crate::bundle::APP_NAME), "TEAM123456")
        .unwrap();
    let calls = std::fs::read_to_string(t2.join("calls.log")).unwrap();
    assert_eq!(calls.lines().count(), 1, "{calls}");
}

#[test]
fn a_release_with_the_setup_app_passes_vrelay_015s_updater_checks() {
    // 0.1.5's updater reads the tarball with the tar rules the updater has
    // today (src/tarcheck.rs is unchanged since the 0.1.5 release commit,
    // 12c74231e), runs its own `check_unpacked`, and verifies only the bare
    // `vrelay` and `install`: the nested app is just more entries to it.
    let t = test_dir("pkg-old-updater-setup");
    let folder = release_folder_with_setup(&t);
    let tools = fake_codesign_that_marks(&t);
    seal_and_sign(
        &folder,
        Signing::DeveloperId {
            tools: &tools,
            backoff: Duration::from_millis(1),
        },
    )
    .unwrap();
    let p = pack(&folder, &v(), &t.join("out"), Path::new("tar")).unwrap();
    let top = vitruvian_relay_connector::update::folder_name(&v());
    let unpacked = t.join("unpacked");
    std::fs::create_dir_all(&unpacked).unwrap();
    let said = vitruvian_relay_connector::tarcheck::unpack_file(
        &p.tarball,
        &unpacked,
        &vitruvian_relay_connector::tarcheck::LIMITS,
        &top,
    )
    .unwrap();
    assert_eq!(said.entries as usize, listing(&p.tarball).len());
    let old = check_unpacked_v015(&unpacked, &v()).unwrap();
    assert!(old.join(NESTED).is_dir());
    assert!(std::fs::read(old.join("vrelay"))
        .unwrap()
        .ends_with(b"SIGNED"));
    // The deepest path is far inside the updater's limits.
    let deepest = listing(&p.tarball)
        .iter()
        .filter(|n| n.contains("Relay Setup.app"))
        .map(|n| (n.split('/').count(), n.len()))
        .max()
        .unwrap();
    assert!(deepest.0 <= 10 && deepest.1 < 256, "{deepest:?}");
}
