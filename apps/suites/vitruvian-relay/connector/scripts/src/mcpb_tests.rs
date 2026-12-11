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

//! The Claude Desktop extension (`mcpb.rs`): the zip, the manifest checks and
//! the real extension's files. Each check has a test that fails without it.

use crate::layout::test_dir;
use crate::mcpb::*;
use std::path::{Path, PathBuf};
use vitruvian_relay_connector::version::Version;

fn v() -> Version {
    Version::parse("0.3.1").unwrap()
}

fn manifest(version: &str) -> serde_json::Value {
    serde_json::json!({
        "manifest_version": "0.3", "name": "vitruvian-desktop-relay-mcp", "version": version,
        "description": "d", "author": {"name": "a"},
        "server": {"type": "binary", "entry_point": "server/launch.sh",
                   "mcp_config": {"command": "/bin/sh", "args": ["${__dirname}/server/launch.sh"]}},
    })
}

fn entry(path: &str, mode: u32, data: &[u8]) -> Entry {
    Entry {
        path: path.into(),
        mode,
        data: data.to_vec(),
    }
}

fn good(version: &str) -> Vec<Entry> {
    vec![
        entry(
            "manifest.json",
            0o644,
            manifest(version).to_string().as_bytes(),
        ),
        entry("server/launch.sh", 0o644, b"exec true\n"),
    ]
}

fn with(edit: impl FnOnce(&mut serde_json::Value)) -> Vec<Entry> {
    let mut m = manifest("0.3.1");
    edit(&mut m);
    vec![
        entry("manifest.json", 0o644, m.to_string().as_bytes()),
        entry("server/launch.sh", 0o644, b"exec true\n"),
    ]
}

fn real_folder() -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("run under bazel test"))
        .join("_main/apps/suites/vitruvian-relay/connector/plugin/claude-desktop")
}

#[test]
fn crc32_is_the_zip_one() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b""), 0);
    assert_eq!(crc32(b"a"), 0xE8B7_BE43);
}

#[test]
fn a_zip_reads_back_exactly() {
    let entries = vec![
        entry("manifest.json", 0o644, b"{}"),
        entry("server/launch.sh", 0o755, b"#!/bin/sh\n"),
        entry("empty", 0o644, b""),
        entry("caf\u{e9}/\u{2615}.txt", 0o644, "\u{e9}".as_bytes()),
    ];
    let bytes = zip(&entries).unwrap();
    assert_eq!(unzip(&bytes).unwrap(), entries);
    assert_eq!(unzip(&zip(&[]).unwrap()).unwrap(), []);
}

#[test]
fn the_same_files_always_make_the_same_bytes() {
    let a = zip(&good("0.3.1")).unwrap();
    assert_eq!(a, zip(&good("0.3.1")).unwrap());
    assert_ne!(a, zip(&good("0.3.2")).unwrap());
}

#[test]
fn a_zip_that_is_damaged_or_unsafe_is_refused() {
    let bytes = zip(&good("0.3.1")).unwrap();
    // A changed byte of a file's contents: its CRC no longer matches.
    let at = bytes.windows(10).position(|w| w == b"exec true\n").unwrap();
    let mut bad = bytes.clone();
    bad[at] ^= 1;
    assert!(unzip(&bad).unwrap_err().contains("CRC"));
    // Cut short.
    assert!(unzip(&bytes[..bytes.len() - 30]).is_err());
    assert!(unzip(b"not a zip at all").is_err());
    // Names that would write outside the folder, or twice.
    for name in ["../escape", "/abs/path", "a/../b", "a//b", ""] {
        let z = zip(&[entry(name, 0o644, b"x")]).unwrap();
        assert!(
            unzip(&z).unwrap_err().contains("plain relative path"),
            "{name:?}"
        );
    }
    let z = zip(&[entry("a", 0o644, b"1"), entry("a", 0o644, b"2")]).unwrap();
    assert!(unzip(&z).unwrap_err().contains("twice"));
    // Compressed entries are not read.
    let mut z = zip(&[entry("a", 0o644, b"1")]).unwrap();
    let cd = z
        .windows(4)
        .position(|w| w == [0x50, 0x4b, 0x01, 0x02])
        .unwrap();
    z[cd + 10] = 8;
    assert!(unzip(&z).unwrap_err().contains("compressed"));
}

#[test]
fn the_system_unzip_agrees_it_is_a_valid_zip_with_the_modes_kept() {
    // An independent reader, where there is one (not every CI image has it).
    let Ok(probe) = std::process::Command::new("unzip").arg("-v").output() else {
        return;
    };
    if !probe.status.success() {
        return;
    }
    let t = test_dir("mcpb-unzip");
    std::fs::create_dir_all(&t).unwrap();
    let file = t.join("x.mcpb");
    std::fs::write(
        &file,
        zip(&[
            entry("manifest.json", 0o644, b"{}"),
            entry("server/launch.sh", 0o755, b"#!/bin/sh\n"),
        ])
        .unwrap(),
    )
    .unwrap();
    let tested = std::process::Command::new("unzip")
        .arg("-tq")
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        tested.status.success(),
        "{}{}",
        String::from_utf8_lossy(&tested.stdout),
        String::from_utf8_lossy(&tested.stderr)
    );
    let out = t.join("out");
    let un = std::process::Command::new("unzip")
        .arg("-q")
        .arg(&file)
        .arg("-d")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        un.status.success(),
        "{}",
        String::from_utf8_lossy(&un.stderr)
    );
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::read_to_string(out.join("server/launch.sh")).unwrap(),
        "#!/bin/sh\n"
    );
    assert_eq!(
        std::fs::metadata(out.join("server/launch.sh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0o111
    );
    assert_eq!(
        std::fs::metadata(out.join("manifest.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0
    );
}

#[test]
fn a_manifest_must_be_a_good_binary_manifest_for_this_release() {
    assert!(check_manifest(&good("0.3.1"), &v()).is_ok());
    let bad = |entries: Vec<Entry>, why: &str| {
        let e = check_manifest(&entries, &v()).unwrap_err();
        assert!(e.contains(why), "wanted {why:?}: {e}");
    };
    bad(
        vec![entry("server/launch.sh", 0o644, b"x")],
        "no manifest.json",
    );
    bad(
        vec![entry("manifest.json", 0o644, b"{nope")],
        "does not parse",
    );
    bad(
        with(|m| m["manifest_version"] = "0.1".into()),
        "manifest_version",
    );
    bad(
        with(|m| {
            m.as_object_mut().unwrap().remove("manifest_version");
        }),
        "manifest_version",
    );
    for (field, gone) in [("name", "name"), ("description", "description")] {
        bad(
            with(|m| {
                m.as_object_mut().unwrap().remove(field);
            }),
            gone,
        );
    }
    bad(
        with(|m| {
            m["author"].as_object_mut().unwrap().remove("name");
        }),
        "author.name",
    );
    bad(
        with(|m| {
            m["server"]["mcp_config"]
                .as_object_mut()
                .unwrap()
                .remove("command");
        }),
        "server.mcp_config.command",
    );
    // The version moves with the connector, or the release fails.
    bad(with(|m| m["version"] = "0.3.0".into()), "not 0.3.1");
    // A binary server, with an entry point that is in the zip.
    bad(with(|m| m["server"]["type"] = "node".into()), "binary");
    bad(
        with(|m| m["server"]["entry_point"] = "server/missing".into()),
        "not in it",
    );
    bad(
        with(|m| {
            m["server"].as_object_mut().unwrap().remove("entry_point");
        }),
        "entry_point",
    );
}

#[test]
fn a_folder_is_read_sorted_with_normalised_modes_and_no_junk() {
    use std::os::unix::fs::PermissionsExt;
    let t = test_dir("mcpb-folder");
    let d = t.join("claude-desktop");
    std::fs::create_dir_all(d.join("server")).unwrap();
    std::fs::write(d.join("server/launch.sh"), "x").unwrap();
    std::fs::set_permissions(
        d.join("server/launch.sh"),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    std::fs::write(d.join("manifest.json"), "{}").unwrap();
    std::fs::set_permissions(
        d.join("manifest.json"),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    std::fs::write(d.join(".DS_Store"), "junk").unwrap();
    std::fs::write(d.join("server/._launch.sh"), "junk").unwrap();
    let got = read_folder(&d).unwrap();
    assert_eq!(
        got.iter()
            .map(|e| (e.path.as_str(), e.mode))
            .collect::<Vec<_>>(),
        [("manifest.json", 0o644), ("server/launch.sh", 0o755)]
    );
    // A link is refused.
    std::os::unix::fs::symlink("/etc/passwd", d.join("link")).unwrap();
    assert!(read_folder(&d).unwrap_err().contains("link"));
}

fn release_folder(t: &Path, version: &str, with_plugin: bool, with_desktop: bool) -> PathBuf {
    let folder = t.join("vrelay-x");
    if with_plugin {
        std::fs::create_dir_all(folder.join("plugin/skills")).unwrap();
    }
    if with_desktop {
        let d = folder.join(FOLDER);
        std::fs::create_dir_all(d.join("server")).unwrap();
        std::fs::write(d.join("manifest.json"), manifest(version).to_string()).unwrap();
        std::fs::write(d.join("server/launch.sh"), "exec true\n").unwrap();
    }
    folder
}

#[test]
fn write_makes_the_extension_from_the_release_folders_own_plugin() {
    let t = test_dir("mcpb-write");
    let folder = release_folder(&t, "0.3.1", true, true);
    let out = t.join("out");
    let path = write(&folder, &v(), &out).unwrap().unwrap();
    assert_eq!(path, out.join("vitruvian-desktop-relay-mcp-0.3.1.mcpb"));
    let got = check_file(&path, &v()).unwrap();
    assert_eq!(
        got.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
        ["manifest.json", "server/launch.sh"]
    );
    // What is in it is what the folder holds, byte for byte.
    assert_eq!(
        got[1].data,
        std::fs::read(folder.join(FOLDER).join("server/launch.sh")).unwrap()
    );
    // No plugin folder at all: no extension (an old layout), but a plugin
    // folder without one is an error, never a release without it.
    let t2 = test_dir("mcpb-write-none");
    assert_eq!(
        write(
            &release_folder(&t2, "0.3.1", false, false),
            &v(),
            &t2.join("o")
        )
        .unwrap(),
        None
    );
    let t3 = test_dir("mcpb-write-missing");
    let err = write(
        &release_folder(&t3, "0.3.1", true, false),
        &v(),
        &t3.join("o"),
    )
    .unwrap_err();
    assert!(err.contains("has no claude-desktop/"), "{err}");
    assert!(!t3.join("o").exists());
    // And one for another version is refused before anything is written.
    let t4 = test_dir("mcpb-write-old");
    let err = write(
        &release_folder(&t4, "0.0.1", true, true),
        &v(),
        &t4.join("o"),
    )
    .unwrap_err();
    assert!(err.contains("not 0.3.1"), "{err}");
    assert!(!t4.join("o").exists());
}

#[test]
fn the_name_is_per_version_and_not_per_platform() {
    assert_eq!(mcpb_name(&v()), "vitruvian-desktop-relay-mcp-0.3.1.mcpb");
}

#[test]
fn the_real_extension_passes_the_checks_for_the_current_version() {
    // Bazel's runfiles are links; `package` copies them into the release folder
    // first, and so does this.
    let t = test_dir("mcpb-real");
    let copy = t.join("claude-desktop");
    crate::layout::copy_tree(&real_folder(), &copy).unwrap();
    let entries = read_folder(&copy).unwrap();
    assert_eq!(
        entries.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
        ["manifest.json", "server/launch.sh"]
    );
    check_manifest(&entries, &Version::current()).unwrap();
    // And it survives the zip.
    assert_eq!(unzip(&zip(&entries).unwrap()).unwrap(), entries);
}

/// The end of a zip64 archive with no entries: with its locator (`locator`),
/// or only the end record whose counts and offset are all ones.
pub(crate) fn zip64_end_record(locator: bool) -> Vec<u8> {
    let mut b = Vec::new();
    if locator {
        b.extend(0x0706_4b50u32.to_le_bytes()); // zip64 end locator
        b.extend(0u32.to_le_bytes());
        b.extend(0u64.to_le_bytes());
        b.extend(1u32.to_le_bytes());
    }
    b.extend(0x0605_4b50u32.to_le_bytes()); // end record
    b.extend(0u16.to_le_bytes());
    b.extend(0u16.to_le_bytes());
    b.extend(0xffffu16.to_le_bytes());
    b.extend(0xffffu16.to_le_bytes());
    b.extend(0xffff_ffffu32.to_le_bytes());
    b.extend(0xffff_ffffu32.to_le_bytes());
    b.extend(0u16.to_le_bytes());
    b
}

#[test]
fn a_zip64_archive_is_refused_by_name_not_misread() {
    for locator in [true, false] {
        for tree in [false, true] {
            let bytes = zip64_end_record(locator);
            let err = if tree {
                unzip_tree(&bytes)
            } else {
                unzip(&bytes)
            }
            .unwrap_err();
            assert!(
                err.contains("zip64"),
                "locator {locator} tree {tree}: {err}"
            );
        }
    }
    // A zip that is not zip64 still reads.
    assert_eq!(unzip(&zip(&[]).unwrap()).unwrap(), []);
}
