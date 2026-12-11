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

//! The payload hash: what it covers, what fills the installer's slot, and
//! that a changed byte is caught.

use crate::layout::{fake_package, rg_platform, test_dir};
use crate::payload::*;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

fn write(p: &Path, body: &str, mode: u32) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A small tree: a file, an executable, an empty folder and a relative link.
fn tree(name: &str) -> PathBuf {
    let t = test_dir(name).join("tree");
    write(&t.join("a/one.js"), "one\n", 0o644);
    write(&t.join("a/run"), "#!/bin/sh\n", 0o755);
    std::fs::create_dir_all(t.join("empty")).unwrap();
    symlink("a/one.js", t.join("link")).unwrap();
    t
}

fn h(t: &Path) -> String {
    tree_hash(t).unwrap()
}

#[test]
fn the_hash_is_the_same_for_the_same_tree_however_it_was_made() {
    let a = tree("hash-same-a");
    let b = test_dir("hash-same-b").join("tree");
    // Made in another order, with other write bits and an older mtime.
    std::fs::create_dir_all(&b).unwrap();
    symlink("a/one.js", b.join("link")).unwrap();
    std::fs::create_dir_all(b.join("empty")).unwrap();
    write(&b.join("a/run"), "#!/bin/sh\n", 0o700);
    write(&b.join("a/one.js"), "one\n", 0o664);
    assert_eq!(h(&a), h(&b));
    assert_eq!(h(&a).len(), 64);
}

#[test]
fn one_changed_byte_changes_the_hash() {
    let t = tree("hash-byte");
    let before = h(&t);
    write(&t.join("a/one.js"), "onf\n", 0o644);
    assert_ne!(before, h(&t));
}

#[test]
fn every_kind_of_change_changes_the_hash() {
    let base = h(&tree("hash-base"));
    type Change = fn(&Path);
    let changes: [(&str, Change); 9] = [
        ("a file added", |t| write(&t.join("a/two.js"), "x", 0o644)),
        ("a file removed", |t| {
            std::fs::remove_file(t.join("a/one.js")).unwrap()
        }),
        ("an empty folder added", |t| {
            std::fs::create_dir_all(t.join("more")).unwrap()
        }),
        ("an empty folder removed", |t| {
            std::fs::remove_dir(t.join("empty")).unwrap()
        }),
        ("a file renamed", |t| {
            std::fs::rename(t.join("a/one.js"), t.join("a/uno.js")).unwrap()
        }),
        ("the executable bit taken off", |t| {
            std::fs::set_permissions(t.join("a/run"), std::fs::Permissions::from_mode(0o644))
                .unwrap()
        }),
        ("the executable bit put on", |t| {
            std::fs::set_permissions(t.join("a/one.js"), std::fs::Permissions::from_mode(0o755))
                .unwrap()
        }),
        ("a link pointed elsewhere", |t| {
            std::fs::remove_file(t.join("link")).unwrap();
            symlink("a/run", t.join("link")).unwrap();
        }),
        ("a link swapped for a copy of what it pointed to", |t| {
            std::fs::remove_file(t.join("link")).unwrap();
            write(&t.join("link"), "one\n", 0o644);
        }),
    ];
    for (what, change) in changes {
        let t = tree("hash-change");
        change(&t);
        assert_ne!(base, h(&t), "{what} did not change the hash");
    }
}

#[test]
fn a_file_cannot_pass_for_a_folder_of_another_name() {
    // "a/b" holding "c" must not hash like "a" holding "b/c"-shaped names.
    let x = test_dir("hash-shape-x").join("t");
    write(&x.join("ab"), "c", 0o644);
    let y = test_dir("hash-shape-y").join("t");
    write(&y.join("a"), "bc", 0o644);
    assert_ne!(h(&x), h(&y));
}

#[test]
fn links_that_leave_the_folder_are_an_error() {
    let t = tree("hash-links");
    symlink("/etc/hosts", t.join("abs")).unwrap();
    assert!(tree_hash(&t).unwrap_err().contains("outside the folder"));
    std::fs::remove_file(t.join("abs")).unwrap();
    symlink("../outside", t.join("up")).unwrap();
    assert!(tree_hash(&t).unwrap_err().contains("outside the folder"));
    // A link that climbs and comes back is fine.
    std::fs::remove_file(t.join("up")).unwrap();
    symlink("../tree/a/one.js", t.join("a/back")).unwrap();
    tree_hash(&t).unwrap();
    // The folder itself must be a folder, not a link or a file.
    let alias = t.parent().unwrap().join("alias");
    symlink(&t, &alias).unwrap();
    assert!(tree_hash(&alias).is_err());
    assert!(tree_hash(&t.join("a/one.js")).is_err());
    assert!(tree_hash(&t.join("nowhere")).is_err());
}

#[test]
fn the_slot_as_compiled_is_well_formed_and_unfilled() {
    let slot = unfilled_slot();
    assert_eq!(parse_slot(&slot).unwrap(), None);
    // So a Bazel build is not sealed.
    assert_eq!(baked().unwrap(), None);
    assert!(slot.starts_with(b"VRELAY-PAYLOAD-SLOT:v3:"));
    assert_eq!(slot.len(), 23 + 4 * 64);
}

#[test]
fn payload_v3_round_trip() {
    // Four different hashes go in, and the same four come back, each in its
    // own field.
    let e = Expected {
        node_modules: "1".repeat(64),
        plugin: Some("2".repeat(64)),
        vrelay: "3".repeat(64),
        app: "4".repeat(64),
    };
    let mut bin = binary_with_slot();
    patch_slot(&mut bin, &e).unwrap();
    let at = bin
        .windows(15)
        .position(|w| w == b"VRELAY-PAYLOAD-")
        .unwrap();
    let slot = &bin[at..at + unfilled_slot().len()];
    assert!(slot.starts_with(b"VRELAY-PAYLOAD-SLOT:v3:"));
    assert_eq!(&slot[23 + 3 * 64..], "4".repeat(64).as_bytes());
    assert_eq!(parse_slot(slot).unwrap(), Some(e));
}

#[test]
fn a_v2_slot_is_refused() {
    // The slot an older installer carried: three fields, the v2 magic. This
    // installer reads v3 only.
    let mut v2 = b"VRELAY-PAYLOAD-SLOT:v2:".to_vec();
    v2.extend("a".repeat(3 * 64).as_bytes());
    assert!(parse_slot(&v2).is_err());
    // Even at the v3 length.
    let mut v2_long = b"VRELAY-PAYLOAD-SLOT:v2:".to_vec();
    v2_long.extend("a".repeat(4 * 64).as_bytes());
    assert!(parse_slot(&v2_long).is_err());
}

fn expected(n: char, p: Option<char>) -> Expected {
    Expected {
        node_modules: n.to_string().repeat(64),
        plugin: p.map(|c| c.to_string().repeat(64)),
        vrelay: "e".repeat(64),
        app: "d".repeat(64),
    }
}

fn binary_with_slot() -> Vec<u8> {
    let mut b = b"\x7fELF-ish bytes before ".to_vec();
    b.extend(unfilled_slot());
    b.extend(b" and after");
    b
}

#[test]
fn a_filled_slot_reads_back_with_and_without_a_plugin() {
    for e in [
        expected('a', Some('b')),
        expected('0', None),
        expected('f', Some('1')),
    ] {
        let mut bin = binary_with_slot();
        patch_slot(&mut bin, &e).unwrap();
        assert!(
            bin.starts_with(b"\x7fELF-ish bytes before "),
            "bytes before are kept"
        );
        assert!(bin.ends_with(b" and after"), "bytes after are kept");
        assert_eq!(bin.len(), binary_with_slot().len());
        let at = bin
            .windows(15)
            .position(|w| w == b"VRELAY-PAYLOAD-")
            .unwrap();
        assert_eq!(
            parse_slot(&bin[at..at + unfilled_slot().len()]).unwrap(),
            Some(e)
        );
    }
}

#[test]
fn patching_needs_exactly_one_unfilled_slot() {
    let e = expected('a', None);
    // None.
    let mut none = b"no slot here".to_vec();
    assert!(patch_slot(&mut none, &e).unwrap_err().contains("found 0"));
    // Two.
    let mut two = binary_with_slot();
    two.extend(unfilled_slot());
    assert!(patch_slot(&mut two, &e).unwrap_err().contains("found 2"));
    // Already filled.
    let mut once = binary_with_slot();
    patch_slot(&mut once, &e).unwrap();
    assert!(patch_slot(&mut once, &e)
        .unwrap_err()
        .contains("already filled"));
    // A cut-short slot.
    let mut cut = unfilled_slot();
    cut.truncate(40);
    assert!(patch_slot(&mut cut, &e).is_err());
    // A hash that is not one.
    let mut bad = binary_with_slot();
    let worse = Expected {
        node_modules: "xyz".into(),
        plugin: None,
        vrelay: "e".repeat(64),
        app: "d".repeat(64),
    };
    assert!(patch_slot(&mut bad, &worse).is_err());
    let upper = Expected {
        node_modules: "A".repeat(64),
        plugin: None,
        vrelay: "e".repeat(64),
        app: "d".repeat(64),
    };
    assert!(patch_slot(&mut bad, &upper).is_err());
    let no_vrelay = Expected {
        vrelay: String::new(),
        ..expected('a', None)
    };
    assert!(patch_slot(&mut bad, &no_vrelay).is_err());
    let no_app = Expected {
        app: String::new(),
        ..expected('a', None)
    };
    assert!(patch_slot(&mut bad, &no_app).is_err());
}

#[test]
fn a_damaged_slot_is_an_error_not_unfilled() {
    let mut slot = unfilled_slot();
    // One field filled and the other not.
    slot[23..23 + 64].copy_from_slice("a".repeat(64).as_bytes());
    assert!(parse_slot(&slot).is_err());
    // Not hex.
    let mut slot = unfilled_slot();
    slot[23..23 + 64].copy_from_slice("g".repeat(64).as_bytes());
    slot[23 + 64..23 + 128].copy_from_slice("0".repeat(64).as_bytes());
    slot[23 + 128..].copy_from_slice("0".repeat(128).as_bytes());
    assert!(parse_slot(&slot).is_err());
    // vrelay's field unfilled while the others are: damaged, not "unfilled".
    let mut slot = unfilled_slot();
    slot[23..23 + 64].copy_from_slice("a".repeat(64).as_bytes());
    slot[23 + 64..23 + 128].copy_from_slice("b".repeat(64).as_bytes());
    assert!(parse_slot(&slot).is_err());
    // The app's field unfilled while the other three are: damaged too.
    let mut slot = unfilled_slot();
    slot[23..23 + 192].copy_from_slice("a".repeat(192).as_bytes());
    assert!(parse_slot(&slot).is_err());
    assert!(parse_slot(b"short").is_err());
    assert!(parse_slot(b"").is_err());
}

/// A release folder: node_modules, the plists, a fake `install` carrying the
/// unfilled slot, `Vitruvian Desktop Relay.app` around a copy of `vrelay`, and (if
/// asked) a plugin folder.
fn release(name: &str, plugin: bool) -> PathBuf {
    let r = test_dir(name).join("vrelay-9.9.9");
    fake_package(&r.join("node_modules"), &rg_platform().unwrap());
    std::fs::write(r.join("com.vitruvian.vrelay.plist"), EMBEDDED_PLIST).unwrap();
    std::fs::write(
        r.join("com.vitruvian.vrelay.update.plist"),
        EMBEDDED_UPDATE_PLIST,
    )
    .unwrap();
    std::fs::write(r.join("vrelay"), "the signed vrelay\n").unwrap();
    crate::bundle::assemble_app(&r, &r.join("vrelay"), "9.9.9").unwrap();
    std::fs::write(r.join("install"), binary_with_slot()).unwrap();
    std::fs::set_permissions(r.join("install"), std::fs::Permissions::from_mode(0o755)).unwrap();
    if plugin {
        write(&r.join("plugin/skills/setup/SKILL.md"), "# setup\n", 0o644);
    }
    r
}

fn sealed_slot(r: &Path) -> Option<Expected> {
    let bin = std::fs::read(r.join("install")).unwrap();
    let at = bin
        .windows(15)
        .position(|w| w == b"VRELAY-PAYLOAD-")
        .unwrap();
    parse_slot(&bin[at..at + unfilled_slot().len()]).unwrap()
}

#[test]
fn seal_puts_the_folders_hashes_in_the_installer() {
    for plugin in [false, true] {
        let r = release("seal", plugin);
        let e = seal(&r).unwrap();
        assert_eq!(e.node_modules, h(&r.join("node_modules")));
        assert_eq!(e.plugin.is_some(), plugin);
        assert_eq!(
            e.vrelay,
            vitruvian_relay_connector::update::sha256_hex(b"the signed vrelay\n")
        );
        assert_eq!(e.app, h(&r.join(crate::bundle::APP_NAME)));
        assert_eq!(sealed_slot(&r), Some(e.clone()));
        // Same file, still executable.
        let mode = std::fs::metadata(r.join("install"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0o111);
        verify(&r, &e).unwrap();
    }
}

#[test]
fn verify_refuses_each_kind_of_change_to_what_was_sealed() {
    type Tamper = fn(&Path);
    let tamper: [(&str, Tamper); 10] = [
        ("a different vrelay beside the installer", |r| {
            std::fs::write(r.join("vrelay"), "an older, vulnerable vrelay\n").unwrap()
        }),
        ("vrelay replaced by a link", |r| {
            std::fs::remove_file(r.join("vrelay")).unwrap();
            symlink("install", r.join("vrelay")).unwrap();
        }),
        ("one byte of a file", |r| {
            let f = std::fs::canonicalize(
                r.join("node_modules/@wonderwhy-er/desktop-commander/dist/index.js"),
            )
            .unwrap();
            let mut b = std::fs::read(&f).unwrap();
            b[0] ^= 1;
            std::fs::write(f, b).unwrap();
        }),
        ("a file added", |r| {
            write(&r.join("node_modules/evil.js"), "x", 0o644)
        }),
        ("rg removed", |r| {
            let rg =
                crate::layout::find_rg(&r.join("node_modules"), &rg_platform().unwrap()).unwrap();
            std::fs::remove_file(rg).unwrap();
        }),
        ("a link retargeted", |r| {
            let l = r.join("node_modules/@wonderwhy-er/desktop-commander");
            std::fs::remove_file(&l).unwrap();
            symlink(
                "../.aspect_rules_js/@vscode+ripgrep@1.18.0/node_modules/@vscode/ripgrep",
                l,
            )
            .unwrap();
        }),
        ("a plugin folder appearing", |r| {
            write(&r.join("plugin/x.md"), "x", 0o644)
        }),
        ("a node_modules that is missing", |r| {
            std::fs::remove_dir_all(r.join("node_modules")).unwrap()
        }),
        ("an app that is missing", |r| {
            std::fs::remove_dir_all(r.join(crate::bundle::APP_NAME)).unwrap()
        }),
        ("a file added to the app", |r| {
            write(
                &r.join(crate::bundle::APP_NAME)
                    .join("Contents/Resources/evil"),
                "x",
                0o644,
            )
        }),
    ];
    for (what, f) in tamper {
        let r = release("verify-tamper", false);
        let e = seal(&r).unwrap();
        f(&r);
        let err = verify(&r, &e);
        assert!(err.is_err(), "{what} was accepted");
    }
    // With a plugin folder: a changed byte in it, and the folder gone.
    let r = release("verify-plugin", true);
    let e = seal(&r).unwrap();
    write(&r.join("plugin/skills/setup/SKILL.md"), "# setuq\n", 0o644);
    let err = verify(&r, &e).unwrap_err();
    assert!(
        err.contains("plugin") && err.contains("does not match"),
        "{err}"
    );
    let r = release("verify-plugin-gone", true);
    let e = seal(&r).unwrap();
    std::fs::remove_dir_all(r.join("plugin")).unwrap();
    assert!(verify(&r, &e).is_err());
}

#[test]
fn seal_refuses_plists_that_are_not_the_ones_compiled_in() {
    for name in [
        "com.vitruvian.vrelay.plist",
        "com.vitruvian.vrelay.update.plist",
    ] {
        let r = release("seal-plist", false);
        std::fs::write(r.join(name), "<plist>other</plist>").unwrap();
        let err = seal(&r).unwrap_err();
        assert!(err.contains(name) && err.contains("compiled"), "{err}");
        // Nothing was written to the installer.
        assert_eq!(
            std::fs::read(r.join("install")).unwrap(),
            binary_with_slot()
        );
    }
}

#[test]
fn verify_with_baked_refuses_an_installer_nobody_sealed() {
    let r = release("baked", false);
    let err = verify_with_baked(&r).unwrap_err();
    assert_eq!(err, NOT_SEALED);
}

#[test]
fn payload_detects_changed_app_byte() {
    let r = release("verify-app-byte", false);
    let e = seal(&r).unwrap();
    verify(&r, &e).unwrap();
    let plist = r.join(crate::bundle::APP_NAME).join("Contents/Info.plist");
    let mut b = std::fs::read(&plist).unwrap();
    let last = b.len() - 2;
    b[last] ^= 1;
    std::fs::write(&plist, b).unwrap();
    let err = verify(&r, &e).unwrap_err();
    assert!(
        err.contains("Vitruvian Desktop Relay.app") && err.contains("does not match"),
        "{err}"
    );
}
