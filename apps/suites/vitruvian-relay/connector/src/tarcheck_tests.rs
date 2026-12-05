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

//! The tarball reader, against archives built byte by byte: each refusal has
//! an archive that trips it, and an archive just short of it that does not.
//! (Plain ustar, and only files, folders and symlinks: see `tarcheck`. The same
//! reader writes what it validated, and the last half of this file is about that.)

use crate::state::test_dir;
use crate::tarcheck::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const TOP: &str = "vrelay-1.0.0";

/// One tar header (ustar), with the checksum filled in.
fn header(name: &str, kind: u8, size: u64, link: &str, mode: u32) -> [u8; 512] {
    let mut h = [0u8; 512];
    let put = |h: &mut [u8; 512], at: usize, s: &[u8], len: usize| {
        h[at..at + s.len().min(len)].copy_from_slice(&s[..s.len().min(len)]);
    };
    put(&mut h, 0, name.as_bytes(), 100);
    put(&mut h, 100, format!("{mode:07o}").as_bytes(), 8);
    put(&mut h, 108, b"0000000", 8);
    put(&mut h, 116, b"0000000", 8);
    put(&mut h, 124, format!("{size:011o}").as_bytes(), 12);
    put(&mut h, 136, b"00000000000", 12);
    h[156] = kind;
    put(&mut h, 157, link.as_bytes(), 100);
    put(&mut h, 257, b"ustar\0", 6);
    put(&mut h, 263, b"00", 2);
    h[148..156].copy_from_slice(b"        ");
    let sum: u64 = h.iter().map(|b| *b as u64).sum();
    put(&mut h, 148, format!("{sum:06o}\0 ").as_bytes(), 8);
    h
}

fn file(name: &str, body: &[u8]) -> Vec<u8> {
    let mut v = header(name, b'0', body.len() as u64, "", 0o644).to_vec();
    v.extend(body);
    v.resize(v.len().div_ceil(512) * 512, 0);
    v
}

fn entry(name: &str, kind: u8, link: &str) -> Vec<u8> {
    header(name, kind, 0, link, 0o755).to_vec()
}

fn archive(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut v: Vec<u8> = parts.concat();
    v.extend(vec![0u8; 1024]);
    v
}

fn check(bytes: &[u8]) -> Result<Summary, String> {
    inspect(bytes, &LIMITS, TOP)
}

fn refused(bytes: &[u8], needle: &str) {
    match check(bytes) {
        Err(e) => assert!(e.contains(needle), "{needle:?} not in {e:?}"),
        Ok(s) => panic!("accepted ({s:?}), wanted a refusal naming {needle:?}"),
    }
}

fn good() -> Vec<Vec<u8>> {
    vec![
        entry("vrelay-1.0.0/", b'5', ""),
        file("vrelay-1.0.0/vrelay", b"binary"),
        entry("vrelay-1.0.0/node_modules/", b'5', ""),
        file("vrelay-1.0.0/node_modules/a/index.js", b"a"),
        entry("vrelay-1.0.0/node_modules/b", b'2', "a"),
        entry("vrelay-1.0.0/node_modules/c", b'2', "../vrelay"),
    ]
}

#[test]
fn a_clean_archive_passes_and_is_counted() {
    let s = check(&archive(&good())).unwrap();
    assert_eq!(s.entries, 6);
    assert!(s.expanded_bytes >= 1024);
}

#[test]
fn an_absolute_path_is_refused() {
    let mut a = good();
    a.push(file("/etc/cron.d/evil", b"x"));
    refused(&archive(&a), "absolute");
    let mut a = good();
    a.push(entry("/vrelay-1.0.0/x", b'5', ""));
    refused(&archive(&a), "absolute");
}

#[test]
fn a_dotdot_path_is_refused() {
    for name in [
        "vrelay-1.0.0/../evil",
        "vrelay-1.0.0/a/../../evil",
        "../vrelay-1.0.0/x",
    ] {
        let mut a = good();
        a.push(file(name, b"x"));
        match check(&archive(&a)) {
            Err(e) => assert!(e.contains("`..`") || e.contains("outside"), "{name}: {e}"),
            Ok(_) => panic!("{name} was accepted"),
        }
    }
}

#[test]
fn a_second_top_folder_is_refused() {
    let mut a = good();
    a.push(file("other/x", b"x"));
    refused(&archive(&a), "outside the one folder");
    refused(
        &archive(&[file("vrelay-1.0.01/x", b"x")]),
        "outside the one folder",
    );
}

// ---- Only ustar, and only files, folders and symlinks ------------------------

/// A pax `x` header carrying the given records.
fn pax(records: &[(&str, &str)]) -> Vec<u8> {
    let mut data = Vec::new();
    for (k, v) in records {
        let body = format!(" {k}={v}\n");
        let mut len = body.len() + 1;
        while len.to_string().len() + body.len() != len {
            len = len.to_string().len() + body.len();
        }
        data.extend(format!("{len}{body}").into_bytes());
    }
    let mut v = header("PaxHeader/x", b'x', data.len() as u64, "", 0o644).to_vec();
    v.extend(&data);
    v.resize(v.len().div_ceil(512) * 512, 0);
    v
}

#[test]
fn a_pax_header_is_refused_whatever_it_says() {
    for records in [
        vec![("path", "vrelay-1.0.0/long/but/honest")],
        vec![("size", "512")],
        vec![("path", "vrelay-1.0.0/../../evil")],
        vec![
            ("GNU.sparse.major", "1"),
            ("GNU.sparse.minor", "0"),
            ("GNU.sparse.realsize", "107374182400"),
        ],
        vec![("linkpath", "/etc/passwd")],
        vec![],
    ] {
        let mut a = good();
        a.push(pax(&records));
        a.push(file("vrelay-1.0.0/after", b"x"));
        refused(&archive(&a), "PAX header");
    }
    // The global form too.
    let mut g = pax(&[("comment", "hello")]);
    g[156] = b'g';
    // (its checksum is stale: fix it)
    let mut h = [0u8; 512];
    h.copy_from_slice(&g[..512]);
    h[148..156].copy_from_slice(b"        ");
    let sum: u64 = h.iter().map(|b| *b as u64).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    g[..512].copy_from_slice(&h);
    let mut a = good();
    a.push(g);
    refused(&archive(&a), "PAX header");
}

#[test]
fn the_pax_size_on_a_hard_link_smuggling_is_refused_by_type_before_any_size_is_read() {
    // A hard link with a pax size that makes `tar` take the next block as its
    // data while a reader that ignores pax reads it as a header: the pax
    // header alone is refused, so the two cannot be made to disagree.
    let mut a = good();
    a.push(pax(&[("size", "512")]));
    a.push(entry("vrelay-1.0.0/h", b'1', "vrelay-1.0.0/vrelay"));
    a.push(file("vrelay-1.0.0/payload", &[0u8; 512]));
    refused(&archive(&a), "PAX header");
}

#[test]
fn a_gnu_sparse_file_is_refused() {
    let mut a = good();
    a.push(entry("vrelay-1.0.0/sparse", b'S', ""));
    refused(&archive(&a), "sparse");
}

#[test]
fn gnu_long_name_headers_are_refused() {
    for kind in *b"LK" {
        let long = b"vrelay-1.0.0/a/long/name\0";
        let mut v = header("././@LongLink", kind, long.len() as u64, "", 0o644).to_vec();
        v.extend(long);
        v.resize(v.len().div_ceil(512) * 512, 0);
        let mut a = good();
        a.push(v);
        a.push(file("vrelay-1.0.0/innocent", b"x"));
        refused(&archive(&a), "GNU long-name");
    }
}

#[test]
fn hard_links_are_refused_even_inside_the_folder() {
    for target in ["vrelay-1.0.0/vrelay", "/etc/passwd", "../x", "other/x"] {
        let mut a = good();
        a.push(entry("vrelay-1.0.0/h", b'1', target));
        refused(&archive(&a), "hard link");
    }
}

#[test]
fn devices_fifos_contiguous_files_and_unknown_types_are_refused() {
    for kind in *b"346" {
        let mut a = good();
        a.push(entry("vrelay-1.0.0/dev", kind, ""));
        refused(&archive(&a), "device or fifo");
    }
    for kind in *b"7SZ9Dqx_" {
        if matches!(kind, b'x' | b'S') {
            continue;
        }
        let mut a = good();
        a.push(entry("vrelay-1.0.0/odd", kind, ""));
        refused(&archive(&a), "type this does not accept");
    }
}

#[test]
fn only_plain_ustar_headers_are_read() {
    // The older GNU "ustar  \0" magic, and no magic at all (V7).
    for (magic, ver) in [
        (&b"ustar "[..], &b" \0"[..]),
        (&b"\0\0\0\0\0\0"[..], &b"\0\0"[..]),
    ] {
        let mut h = header("vrelay-1.0.0/x", b'0', 0, "", 0o644);
        h[257..263].copy_from_slice(
            &[magic, &[0u8; 6][..magic.len().min(6)]].concat()[..6]
                .iter()
                .chain(std::iter::empty())
                .copied()
                .collect::<Vec<u8>>()[..6],
        );
        h[263..265].copy_from_slice(ver);
        h[148..156].copy_from_slice(b"        ");
        let sum: u64 = h.iter().map(|b| *b as u64).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        let mut a = good();
        a.push(h.to_vec());
        refused(&archive(&a), "not plain ustar");
    }
}

#[test]
fn a_folder_or_symlink_that_claims_a_size_is_refused() {
    // A header whose size field moves a reader on by a different number of
    // blocks than `tar` would for it is the point of this: neither may have one.
    for (kind, link) in [(b'5', ""), (b'2', "vrelay")] {
        let mut a = good();
        a.push(header("vrelay-1.0.0/odd", kind, 1024, link, 0o755).to_vec());
        a.push(vec![0u8; 1024]);
        refused(&archive(&a), "folder or symbolic link with a size");
    }
}

// ---- Symlinks: the whole archive is the model --------------------------------

#[test]
fn a_symlink_that_leaves_the_folder_is_refused() {
    for (at, target) in [
        ("vrelay-1.0.0/l", "/etc/passwd"),
        ("vrelay-1.0.0/l", "/"),
        ("vrelay-1.0.0/l", ".."),
        ("vrelay-1.0.0/l", "../x"),
        ("vrelay-1.0.0/a/b/l", "../../../x"),
        ("vrelay-1.0.0/a/l", "b/../../../x"),
        ("vrelay-1.0.0/l", ""),
    ] {
        let mut a = good();
        a.push(entry(at, b'2', target));
        match check(&archive(&a)) {
            Err(e) => assert!(e.contains("symbolic link"), "{at} -> {target:?}: {e}"),
            Ok(_) => panic!("{at} -> {target:?} was accepted"),
        }
    }
    // The same, one step short.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/a/b/l", b'2', "../../x"));
    check(&archive(&a)).unwrap();
}

#[test]
fn a_chain_of_symlinks_that_escapes_only_through_the_chain_is_refused() {
    // Each link on its own stays inside; sym2 goes through sym1 and out.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/a/b/sym1", b'2', "../.."));
    a.push(entry("vrelay-1.0.0/a/b/sym2", b'2', "sym1/../../x"));
    refused(&archive(&a), "leaves its folder");
    // The same two in the other order: the whole archive is read first.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/a/b/sym2", b'2', "sym1/../../x"));
    a.push(entry("vrelay-1.0.0/a/b/sym1", b'2', "../.."));
    refused(&archive(&a), "leaves its folder");
    // a -> b, b -> ../..: from the top folder that is out.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/a", b'2', "b"));
    a.push(entry("vrelay-1.0.0/b", b'2', "../.."));
    refused(&archive(&a), "leaves its folder");
    // A chain that stays inside is fine.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/p", b'2', "q"));
    a.push(entry("vrelay-1.0.0/q", b'2', "r"));
    a.push(entry("vrelay-1.0.0/r", b'2', "vrelay"));
    check(&archive(&a)).unwrap();
    // `sym1/../x` is the top folder's x: in.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/a/b/sym1", b'2', "../.."));
    a.push(entry("vrelay-1.0.0/a/b/sym3", b'2', "sym1/x"));
    check(&archive(&a)).unwrap();
}

#[test]
fn a_loop_or_a_chain_past_the_hop_limit_is_refused() {
    let mut a = good();
    a.push(entry("vrelay-1.0.0/a", b'2', "b"));
    a.push(entry("vrelay-1.0.0/b", b'2', "a"));
    refused(&archive(&a), "symbolic links (a loop?)");
    let mut a = good();
    a.push(entry("vrelay-1.0.0/self", b'2', "self"));
    refused(&archive(&a), "symbolic links (a loop?)");
    // A chain of n links, each to the next, ending at a file.
    let chain = |n: usize| {
        let mut a = good();
        for i in 0..n {
            let target = if i + 1 == n {
                "vrelay".to_string()
            } else {
                format!("l{}", i + 1)
            };
            a.push(entry(&format!("vrelay-1.0.0/l{i}"), b'2', &target));
        }
        archive(&a)
    };
    check(&chain(MAX_LINK_HOPS as usize - 1)).unwrap();
    refused(
        &chain(MAX_LINK_HOPS as usize + 5),
        "more than 40 symbolic links",
    );
}

#[test]
fn nothing_is_written_through_a_symlink_of_the_archive_wherever_it_comes() {
    // After the link...
    let mut a = good();
    a.push(entry("vrelay-1.0.0/l", b'2', "node_modules"));
    a.push(file("vrelay-1.0.0/l/evil.js", b"x"));
    refused(&archive(&a), "through the symbolic link");
    // ...and before it.
    let mut a = good();
    a.push(file("vrelay-1.0.0/l/evil.js", b"x"));
    a.push(entry("vrelay-1.0.0/l", b'2', "node_modules"));
    refused(&archive(&a), "through the symbolic link");
    // A link below a link.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/l", b'2', "node_modules"));
    a.push(entry("vrelay-1.0.0/l/inner", b'2', "x"));
    refused(&archive(&a), "through the symbolic link");
    // A file beside the link is fine.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/l", b'2', "node_modules"));
    a.push(file("vrelay-1.0.0/m", b"x"));
    check(&archive(&a)).unwrap();
}

#[test]
fn two_symlinks_at_one_path_are_refused() {
    let mut a = good();
    a.push(entry("vrelay-1.0.0/l", b'2', "vrelay"));
    a.push(entry("vrelay-1.0.0/l", b'2', "node_modules"));
    refused(&archive(&a), "two entries at the same path");
}

#[test]
fn setuid_and_setgid_modes_are_refused() {
    for mode in [0o4755, 0o2755, 0o6755] {
        let mut a = good();
        a.push(header("vrelay-1.0.0/su", b'0', 0, "", mode).to_vec());
        refused(&archive(&a), "setuid");
    }
    // The sticky bit alone is not one of them.
    let mut a = good();
    a.push(header("vrelay-1.0.0/t", b'0', 0, "", 0o1755).to_vec());
    check(&archive(&a)).unwrap();
}

#[test]
fn too_many_entries_are_refused() {
    let small = Limits {
        max_entries: 6,
        ..LIMITS
    };
    inspect(&archive(&good())[..], &small, TOP).unwrap();
    let mut a = good();
    a.push(file("vrelay-1.0.0/seventh", b"x"));
    let err = inspect(&archive(&a)[..], &small, TOP).unwrap_err();
    assert!(err.contains("more than 6 entries"), "{err}");
}

#[test]
fn a_file_over_the_cap_is_refused_before_it_is_read() {
    let small = Limits {
        max_file_bytes: 1000,
        ..LIMITS
    };
    let mut a = good();
    a.push(file("vrelay-1.0.0/just-fits", &vec![1u8; 1000]));
    inspect(&archive(&a)[..], &small, TOP).unwrap();
    // The header says 1001 bytes; no data follows, and it is still refused
    // for its size, not for the missing data.
    let mut a = good();
    a.push(header("vrelay-1.0.0/big", b'0', 1001, "", 0o644).to_vec());
    let err = inspect(&archive(&a)[..], &small, TOP).unwrap_err();
    assert!(err.contains("a file over 1000 bytes"), "{err}");
}

#[test]
fn an_expansion_past_the_cap_stops_the_reader() {
    let small = Limits {
        max_expanded_bytes: 16 * 1024,
        ..LIMITS
    };
    let mut a = good();
    a.push(file("vrelay-1.0.0/fill", &vec![0u8; 8 * 1024]));
    inspect(&archive(&a)[..], &small, TOP).unwrap();
    // A header that promises a huge file in a small cap is refused at once.
    let mut a = good();
    a.push(header("vrelay-1.0.0/bomb", b'0', 200 * 1024, "", 0o644).to_vec());
    let err = inspect(&archive(&a)[..], &small, TOP).unwrap_err();
    assert!(err.contains("expands to more than 16384 bytes"), "{err}");
    // Entries with no data at all (folders) add up as well: only headers are
    // read, so only the reader's own count of what it has read stops this.
    let mut a = good();
    for i in 0..40 {
        a.push(entry(&format!("vrelay-1.0.0/d{i}/"), b'5', ""));
    }
    // (No end-of-archive blocks: the stream just stops, which is a clean end.)
    let err = inspect(&a.concat()[..], &small, TOP).unwrap_err();
    assert!(err.contains("expands to more than 16384 bytes"), "{err}");
    // Many small ones add up the same way.
    let mut a = good();
    for i in 0..40 {
        a.push(file(&format!("vrelay-1.0.0/f{i}"), &[1u8; 1]));
    }
    let err = inspect(&archive(&a)[..], &small, TOP).unwrap_err();
    assert!(err.contains("expands to more than"), "{err}");
}

#[test]
fn a_damaged_or_foreign_file_is_not_an_archive() {
    let mut a = archive(&good());
    a[10] ^= 0xff;
    refused(&a, "not a tar archive");
    refused(
        &b"hello, this is not a tarball at all. ".repeat(40),
        "not a tar archive",
    );
    // Cut in the middle of an entry.
    let a = archive(&[file("vrelay-1.0.0/x", &[7u8; 2000])]);
    refused(&a[..700], "ends in the middle");
}

#[test]
fn bytes_after_the_end_are_refused() {
    let mut a = archive(&good());
    a.extend(file("vrelay-1.0.0/after", b"x"));
    refused(&a, "data after its end");
    // Zero padding after the end (a blocking factor) is normal.
    let mut a = archive(&good());
    a.extend(vec![0u8; 8192]);
    check(&a).unwrap();
}

// ---- with the real gzip and tar -------------------------------------------

fn gz(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    let mut c = Command::new("/usr/bin/gzip")
        .arg("-c")
        .stdin(Stdio::piped())
        .stdout(std::fs::File::create(&path).unwrap())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(bytes).unwrap();
    assert!(c.wait().unwrap().success());
    path
}

#[test]
fn a_gzipped_archive_is_read_through_gzip() {
    let t = test_dir("tarcheck-gz");
    std::fs::create_dir_all(&t).unwrap();
    let p = gz(&t, "ok.tar.gz", &archive(&good()));
    assert_eq!(inspect_file(&p, &LIMITS, TOP).unwrap().entries, 6);
    // A bomb: a few KB of gzip, a gigabyte of zeros inside a file's data.
    let mut bomb = vec![header("vrelay-1.0.0/zeros", b'0', 200 * 1024 * 1024, "", 0o644).to_vec()];
    bomb.push(vec![0u8; 1 << 20]);
    let p = gz(&t, "short.tar.gz", &archive(&bomb));
    // (cut short, and refused either way)
    assert!(inspect_file(&p, &LIMITS, TOP).is_err());
    let small = Limits {
        max_expanded_bytes: 64 * 1024,
        ..LIMITS
    };
    let big = archive(&[file("vrelay-1.0.0/z", &vec![0u8; 1 << 20])]);
    let p = gz(&t, "big.tar.gz", &big);
    assert!(
        std::fs::metadata(&p).unwrap().len() < 10_000,
        "the zeros compress"
    );
    let err = inspect_file(&p, &small, TOP).unwrap_err();
    assert!(err.contains("expands to more than 65536"), "{err}");
}

#[test]
fn not_gzip_or_a_corrupt_gzip_is_refused() {
    let t = test_dir("tarcheck-notgz");
    std::fs::create_dir_all(&t).unwrap();
    std::fs::write(t.join("plain.tar"), archive(&good())).unwrap();
    let err = inspect_file(&t.join("plain.tar"), &LIMITS, TOP).unwrap_err();
    assert!(err.contains("not a gzip"), "{err}");
    let ok = gz(&t, "ok.tar.gz", &archive(&good()));
    let mut bytes = std::fs::read(&ok).unwrap();
    let n = bytes.len();
    bytes.truncate(n - 12);
    std::fs::write(t.join("cut.tar.gz"), bytes).unwrap();
    assert!(inspect_file(&t.join("cut.tar.gz"), &LIMITS, TOP).is_err());
    assert!(inspect_file(&t.join("missing.tar.gz"), &LIMITS, TOP).is_err());
}

/// A release-shaped tree: long names, deep links, a real file.
fn release_tree(t: &Path) -> PathBuf {
    let top = t.join("src").join(TOP);
    let deep = top.join("node_modules/.aspect_rules_js/@scope+pkg@1.0.0/node_modules/@scope/pkg");
    let long = deep.join(
        "a-directory-with-a-rather-long-name-to-push-the-path-past-one-hundred-characters-for-sure",
    );
    std::fs::create_dir_all(&long).unwrap();
    std::fs::write(long.join("index.js"), "x").unwrap();
    std::os::unix::fs::symlink(
        ".aspect_rules_js/@scope+pkg@1.0.0/node_modules/@scope/pkg",
        top.join("node_modules/pkg"),
    )
    .unwrap();
    std::fs::write(top.join("vrelay"), "bin").unwrap();
    t.join("src")
}

fn system_tar(t: &Path, format: &str, out: &str) -> PathBuf {
    let src = t.join("src");
    let out = t.join(out);
    let made = Command::new("/usr/bin/tar")
        .args(["--format", format, "-czf"])
        .arg(&out)
        .arg("-C")
        .arg(&src)
        .arg(TOP)
        .env("COPYFILE_DISABLE", "1")
        .status()
        .unwrap();
    assert!(made.success());
    out
}

#[test]
fn what_the_system_tar_writes_as_ustar_is_accepted_and_as_pax_is_not() {
    let t = test_dir("tarcheck-systar");
    release_tree(&t);
    let ustar = system_tar(&t, "ustar", "u.tar.gz");
    let s = inspect_file(&ustar, &LIMITS, TOP).unwrap();
    assert!(s.entries >= 8, "{s:?}");
    // The same tree as pax: long names need extension headers, which a
    // release never holds.
    let pax = system_tar(&t, "pax", "p.tar.gz");
    let err = inspect_file(&pax, &LIMITS, TOP).unwrap_err();
    assert!(err.contains("PAX header"), "{err}");
}

// ---- Names: ASCII, one spelling, no trailing slash on a file -----------------

/// The header of `entry` with one field replaced and the checksum redone.
fn patched(mut h: [u8; 512], at: usize, bytes: &[u8]) -> Vec<u8> {
    h[at..at + bytes.len()].copy_from_slice(bytes);
    h[148..156].copy_from_slice(b"        ");
    let sum: u64 = h.iter().map(|b| *b as u64).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h.to_vec()
}

#[test]
fn a_regular_file_named_with_a_trailing_slash_is_refused_and_hides_nothing() {
    // A header of type 0 whose name ends in `/` and whose size says 512: a
    // reader that treats the name as a folder (as libarchive does) reads the next
    // block as a header; one that obeys the size skips it. Here it is refused
    // for the name, before the size is looked at, so there is nothing to
    // disagree about, and what it would hide is never read.
    let mut a = good();
    a.push(header("vrelay-1.0.0/d/", b'0', 512, "", 0o644).to_vec());
    a.push(entry("vrelay-1.0.0/esc", b'2', "/private/tmp/OUTSIDE"));
    refused(&archive(&a), "ends in a slash");
    // A symlink with a trailing slash too; a folder with one is normal.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/l/", b'2', "node_modules"));
    refused(&archive(&a), "ends in a slash");
    let mut a = good();
    a.push(entry("vrelay-1.0.0/folder/", b'5', ""));
    check(&archive(&a)).unwrap();
}

#[test]
fn empty_dot_and_dotdot_components_are_refused_in_a_path() {
    for name in [
        "vrelay-1.0.0//x",
        "vrelay-1.0.0/a//b",
        "vrelay-1.0.0/./x",
        "./vrelay-1.0.0/x",
        "vrelay-1.0.0/a/./b",
        "vrelay-1.0.0/..",
        "",
    ] {
        let mut a = good();
        a.push(file(name, b"x"));
        assert!(check(&archive(&a)).is_err(), "{name:?} was accepted");
    }
}

#[test]
fn a_path_or_link_target_that_is_not_plain_ascii_is_refused() {
    for name in [
        "vrelay-1.0.0/caf\u{e9}.js",
        "vrelay-1.0.0/\u{1f600}",
        "vrelay-1.0.0/a\u{a0}b",
    ] {
        let mut a = good();
        a.push(file(name, b"x"));
        refused(&archive(&a), "not plain ASCII");
    }
    for ctl in [
        "vrelay-1.0.0/a\tb",
        "vrelay-1.0.0/a\nb",
        "vrelay-1.0.0/a\x7fb",
        "vrelay-1.0.0/a\x1bb",
    ] {
        let mut a = good();
        a.push(file(ctl, b"x"));
        refused(&archive(&a), "not plain ASCII");
    }
    let mut a = good();
    a.push(entry("vrelay-1.0.0/l", b'2', "caf\u{e9}"));
    refused(&archive(&a), "not plain ASCII");
    // A space is plain ASCII.
    let mut a = good();
    a.push(file("vrelay-1.0.0/a file.txt", b"x"));
    check(&archive(&a)).unwrap();
}

#[test]
fn paths_that_differ_only_in_case_are_one_path() {
    for (x, y) in [
        ("vrelay-1.0.0/File", "vrelay-1.0.0/file"),
        ("vrelay-1.0.0/Dir/a", "vrelay-1.0.0/dir/a"),
        ("vrelay-1.0.0/same", "vrelay-1.0.0/same"),
    ] {
        let mut a = good();
        a.push(file(x, b"x"));
        a.push(file(y, b"y"));
        refused(&archive(&a), "two entries at the same path");
    }
    // A file and a folder, or a link and a file, as well.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/Thing/", b'5', ""));
    a.push(file("vrelay-1.0.0/thing", b"x"));
    refused(&archive(&a), "two entries at the same path");
}

#[test]
fn the_case_fold_escape_is_refused() {
    // On the default (case-insensitive) volume `B` is `b`: `b -> ../..` is the
    // top folder, so `m -> B/../../../OUTSIDE` leaves it.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/d1/d2/b", b'2', "../.."));
    a.push(entry("vrelay-1.0.0/d1/d2/m", b'2', "B/../../../OUTSIDE"));
    refused(&archive(&a), "leaves its folder");
    // Written through a link under another spelling of its name.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/l", b'2', "node_modules"));
    a.push(file("vrelay-1.0.0/L/evil.js", b"x"));
    refused(&archive(&a), "through the symbolic link");
    // A chain by other spellings is followed too.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/a", b'2', "B"));
    a.push(entry("vrelay-1.0.0/b", b'2', "../.."));
    refused(&archive(&a), "leaves its folder");
    // The same spelling it is, and in the folder: accepted.
    let mut a = good();
    a.push(entry("vrelay-1.0.0/d1/d2/b", b'2', "../.."));
    a.push(entry("vrelay-1.0.0/d1/d2/m", b'2', "b/x"));
    check(&archive(&a)).unwrap();
}

#[test]
fn numbers_in_a_header_are_plain_octal_and_nothing_else() {
    // What a lenient reader would take: other white space or bytes around the
    // digits, a space inside, anything after the padding.
    let plain = header("vrelay-1.0.0/x", b'0', 0, "", 0o644);
    for (label, size) in [
        ("form feed before", b"\x0c0000000000\0".to_vec()),
        ("nbsp before", b"\xa000000000000".to_vec()),
        ("vertical tab", b"\x0b0000000000\0".to_vec()),
        ("space inside", b"00000 000000\0".to_vec()),
        ("letter", b"0000000000a\0".to_vec()),
        ("digit 8", b"00000000008\0".to_vec()),
        ("garbage after the padding", b"0000000\0\0\0\0x".to_vec()),
        ("minus", b"-0000000000\0".to_vec()),
        ("plus", b"+0000000000\0".to_vec()),
        ("empty", b"\0\0\0\0\0\0\0\0\0\0\0\0".to_vec()),
        ("base 256", b"\x80\0\0\0\0\0\0\0\0\0\0\x01".to_vec()),
    ] {
        let mut a = good();
        a.push(patched(plain, 124, &size));
        assert!(check(&archive(&a)).is_err(), "{label}: accepted");
    }
    // What is allowed: digits, then NULs or spaces.
    for size in [
        &b"00000000000\0"[..],
        b"0000000000 \0",
        b"  00000000 \0",
        b"0           ",
        b"0\0\0\0\0\0\0\0\0\0\0\0",
    ] {
        let mut a = good();
        a.push(patched(plain, 124, size));
        check(&archive(&a)).unwrap_or_else(|e| panic!("{size:?}: {e}"));
    }
}

// ---- Writing what was validated ----------------------------------------------

fn tree_of(root: &Path) -> std::collections::BTreeMap<String, String> {
    fn walk(base: &Path, dir: &Path, out: &mut std::collections::BTreeMap<String, String>) {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        names.sort();
        for p in names {
            let rel = p.strip_prefix(base).unwrap().display().to_string();
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.file_type().is_symlink() {
                out.insert(
                    rel,
                    format!("-> {}", std::fs::read_link(&p).unwrap().display()),
                );
            } else if m.is_dir() {
                out.insert(rel.clone(), "dir".into());
                walk(base, &p, out);
            } else {
                use std::os::unix::fs::PermissionsExt;
                let exec = if m.permissions().mode() & 0o111 != 0 {
                    "x"
                } else {
                    "-"
                };
                out.insert(
                    rel,
                    format!("{exec} {}", std::fs::read_to_string(&p).unwrap()),
                );
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn exec_file(name: &str, body: &[u8]) -> Vec<u8> {
    let mut v = header(name, b'0', body.len() as u64, "", 0o755).to_vec();
    v.extend(body);
    v.resize(v.len().div_ceil(512) * 512, 0);
    v
}

fn fresh(name: &str) -> (PathBuf, PathBuf) {
    let t = test_dir(name);
    let dest = t.join("unpacked");
    std::fs::create_dir_all(&dest).unwrap();
    (t, dest)
}

#[test]
fn what_was_validated_is_what_is_written() {
    let (t, dest) = fresh("tarcheck-unpack");
    let parts = vec![
        entry("vrelay-1.0.0/", b'5', ""),
        exec_file("vrelay-1.0.0/vrelay", b"binary"),
        file("vrelay-1.0.0/node_modules/a/index.js", b"module a"),
        // No folder entry for `deep/er`: its parents are made.
        file("vrelay-1.0.0/deep/er/f.txt", b"deep"),
        entry("vrelay-1.0.0/empty/", b'5', ""),
        entry("vrelay-1.0.0/node_modules/b", b'2', "a"),
        entry("vrelay-1.0.0/node_modules/up", b'2', "../vrelay"),
    ];
    let tarball = gz(&t, "r.tar.gz", &archive(&parts));
    let said = unpack_file(&tarball, &dest, &LIMITS, TOP).unwrap();
    assert_eq!(said.entries, 7);
    let want: std::collections::BTreeMap<String, String> = [
        ("vrelay-1.0.0", "dir"),
        ("vrelay-1.0.0/vrelay", "x binary"),
        ("vrelay-1.0.0/node_modules", "dir"),
        ("vrelay-1.0.0/node_modules/a", "dir"),
        ("vrelay-1.0.0/node_modules/a/index.js", "- module a"),
        ("vrelay-1.0.0/node_modules/b", "-> a"),
        ("vrelay-1.0.0/node_modules/up", "-> ../vrelay"),
        ("vrelay-1.0.0/deep", "dir"),
        ("vrelay-1.0.0/deep/er", "dir"),
        ("vrelay-1.0.0/deep/er/f.txt", "- deep"),
        ("vrelay-1.0.0/empty", "dir"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    assert_eq!(tree_of(&dest), want);
    // The spool is gone.
    assert!(std::fs::read_dir(&t).unwrap().all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".tar-spool")));
}

#[test]
fn nothing_is_written_when_any_part_of_the_archive_is_refused() {
    // A good first half, and an entry later that is not: the folder stays empty.
    for bad in [
        entry("vrelay-1.0.0/esc", b'2', "/etc"),
        entry("vrelay-1.0.0/h", b'1', "vrelay-1.0.0/vrelay"),
        file("vrelay-1.0.0/../evil", b"x"),
        file("other/x", b"x"),
    ] {
        let (t, dest) = fresh("tarcheck-unpack-refused");
        let mut a = good();
        a.push(bad);
        let tarball = gz(&t, "r.tar.gz", &archive(&a));
        assert!(unpack_file(&tarball, &dest, &LIMITS, TOP).is_err());
        assert!(
            std::fs::read_dir(&dest).unwrap().next().is_none(),
            "something was written"
        );
        assert!(std::fs::read_dir(&t).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".tar-spool")));
    }
}

#[test]
fn it_unpacks_only_into_an_empty_folder() {
    let (t, dest) = fresh("tarcheck-unpack-nonempty");
    std::fs::write(dest.join("mine"), "keep").unwrap();
    let tarball = gz(&t, "r.tar.gz", &archive(&good()));
    let err = unpack_file(&tarball, &dest, &LIMITS, TOP).unwrap_err();
    assert!(err.contains("not empty"), "{err}");
    assert_eq!(std::fs::read_to_string(dest.join("mine")).unwrap(), "keep");
}

/// An archive as the writer sees it, built by hand (not validated): to prove
/// what the *writer* does if the model had been wrong.
fn raw_archive(entries: Vec<Entry>) -> (std::fs::File, Archive) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut spool = tempfile_in(&test_dir(&format!("tarcheck-raw-{n}")));
    let mut at = 0u64;
    let entries = entries
        .into_iter()
        .map(|mut e| {
            if let Kind::File { size, offset, .. } = &mut e.kind {
                *offset = at;
                at += *size;
                spool.write_all(&vec![b'D'; *size as usize]).unwrap();
            }
            e
        })
        .collect();
    (
        spool,
        Archive {
            entries,
            expanded_bytes: at,
        },
    )
}

fn tempfile_in(dir: &Path) -> std::fs::File {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.join("spool"))
        .unwrap()
}

fn comps(p: &str) -> Vec<Vec<u8>> {
    p.split('/').map(|c| c.as_bytes().to_vec()).collect()
}

fn file_entry(p: &str, size: u64) -> Entry {
    Entry {
        path: comps(p),
        kind: Kind::File {
            size,
            offset: 0,
            exec: false,
        },
    }
}

fn link_entry(p: &str, to: &str) -> Entry {
    Entry {
        path: comps(p),
        kind: Kind::Link {
            target: to.as_bytes().to_vec(),
        },
    }
}

#[test]
fn a_file_is_never_written_through_a_symlink_even_if_the_model_were_wrong() {
    // The link comes first in the entry list, pointing out of the folder, and
    // a file sits "inside" it: what a model that missed the link would let by.
    // Files are written before any link exists, so the file lands in a real
    // folder named `l`, and making the link then fails because `l` is there.
    let (t, dest) = fresh("tarcheck-order");
    let outside = t.join("OUTSIDE");
    std::fs::create_dir_all(&outside).unwrap();
    let (spool, a) = raw_archive(vec![
        link_entry("vrelay-1.0.0/l", outside.to_str().unwrap()),
        file_entry("vrelay-1.0.0/l/evil.js", 4),
    ]);
    let err = unpack(&a, &spool, &dest).unwrap_err();
    assert!(err.contains("link"), "{err}");
    assert!(
        std::fs::read_dir(&outside).unwrap().next().is_none(),
        "a file was written through the link"
    );
    // Relative targets that climb out are no different.
    let (spool, a) = raw_archive(vec![
        link_entry("vrelay-1.0.0/up", "../../OUTSIDE"),
        file_entry("vrelay-1.0.0/up/evil.js", 4),
    ]);
    let (_t2, dest2) = fresh("tarcheck-order-rel");
    assert!(unpack(&a, &spool, &dest2).is_err());
    assert!(std::fs::read_dir(&outside).unwrap().next().is_none());
}

#[test]
fn a_file_that_already_exists_is_an_error_not_an_overwrite() {
    // Two entries at one path, which the model refuses, but the writer would
    // too: O_EXCL.
    let (_t, dest) = fresh("tarcheck-excl");
    let (spool, a) = raw_archive(vec![
        file_entry("vrelay-1.0.0/f", 3),
        file_entry("vrelay-1.0.0/f", 3),
    ]);
    let err = unpack(&a, &spool, &dest).unwrap_err();
    assert!(
        err.contains("File exists") || err.contains("exists"),
        "{err}"
    );
    // A file in the way of a folder, and a folder in the way of a file.
    let (_t, dest) = fresh("tarcheck-excl2");
    let (spool, a) = raw_archive(vec![
        file_entry("vrelay-1.0.0/f", 1),
        file_entry("vrelay-1.0.0/f/inner", 1),
    ]);
    assert!(unpack(&a, &spool, &dest).is_err());
    let (_t, dest) = fresh("tarcheck-excl3");
    let (spool, a) = raw_archive(vec![
        Entry {
            path: comps("vrelay-1.0.0/d"),
            kind: Kind::Dir,
        },
        file_entry("vrelay-1.0.0/d", 1),
    ]);
    assert!(unpack(&a, &spool, &dest).is_err());
    // And a link where something is.
    let (_t, dest) = fresh("tarcheck-excl4");
    let (spool, a) = raw_archive(vec![
        file_entry("vrelay-1.0.0/f", 1),
        link_entry("vrelay-1.0.0/f", "g"),
    ]);
    assert!(unpack(&a, &spool, &dest).is_err());
}

#[test]
fn no_external_unpacker_is_run_only_gzip_and_once() {
    let (t, dest) = fresh("tarcheck-no-tar");
    // A gzip that notes how it was run, then is the real one.
    let log = t.join("calls.log");
    let stub = t.join("gzip");
    std::fs::write(
        &stub,
        format!(
            "#!/bin/sh\necho \"$@\" >> {}\nexec /usr/bin/gzip \"$@\"\n",
            log.display()
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let tarball = gz(&t, "r.tar.gz", &archive(&good()));
    unpack_file_with(&stub, &tarball, &dest, &LIMITS, TOP).unwrap();
    let calls = std::fs::read_to_string(&log).unwrap();
    assert_eq!(calls.lines().count(), 1, "{calls}");
    assert_eq!(calls.trim(), format!("-dc {}", tarball.display()));
}

#[test]
fn what_the_system_tar_wrote_unpacks_to_the_same_tree() {
    let t = test_dir("tarcheck-systar-unpack");
    release_tree(&t);
    let ustar = system_tar(&t, "ustar", "u.tar.gz");
    let dest = t.join("out");
    std::fs::create_dir_all(&dest).unwrap();
    unpack_file(&ustar, &dest, &LIMITS, TOP).unwrap();
    let mut want = tree_of(&t.join("src"));
    want.retain(|_, _| true);
    assert_eq!(tree_of(&dest), want);
}

// ---- Caps on what the reader holds and creates before the signature ----------

/// A folder entry whose path is split over ustar's `prefix` and `name` fields,
/// so it can be longer than 100 bytes.
fn deep_dir(path: &str) -> Vec<u8> {
    let full = format!("{path}/");
    let at = full[..full.len() - 1]
        .match_indices('/')
        .map(|(i, _)| i)
        .find(|i| full.len() - (i + 1) <= 100 && *i <= 155)
        .expect("a place to split");
    let mut h = header(&full[at + 1..], b'5', 0, "", 0o755);
    h[345..345 + at].copy_from_slice(&full.as_bytes()[..at]);
    h[148..156].copy_from_slice(b"        ");
    let sum: u64 = h.iter().map(|b| *b as u64).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h.to_vec()
}

fn nested(depth: usize, last: &str) -> String {
    let mut p = String::from(TOP);
    for _ in 1..depth {
        p.push_str("/a");
    }
    p.push('/');
    p.push_str(last);
    p
}

#[test]
fn the_caps_are_twice_the_real_package_and_the_real_one_is_inside_them() {
    // Measured on the 0.1.0 package: 29,198 entries, 1,237 symlinks,
    // 3,190,247 bytes of paths, 14 components at the deepest. The package test unpacks the real thing
    // with these limits.
    assert_eq!(LIMITS.max_entries, 60_000);
    assert_eq!(LIMITS.max_depth, 32);
    assert_eq!(LIMITS.max_links, 5_000);
    assert_eq!(LIMITS.max_total_path_bytes, 8 * 1024 * 1024);
}

#[test]
fn a_path_over_the_depth_cap_is_refused_and_one_at_it_is_not() {
    let mut a = good();
    a.push(deep_dir(&nested(LIMITS.max_depth, "x")));
    // `nested(32, x)` has 33 components: one too many.
    refused(&archive(&a), "folders deep");
    let mut a = good();
    a.push(deep_dir(&nested(LIMITS.max_depth - 1, "x")));
    check(&archive(&a)).unwrap();
}

#[test]
fn ninety_nine_thousand_folders_a_hundred_deep_are_refused_at_the_first_deep_one() {
    // 600 KB gzipped, a gigabyte of memory and 26 s under the old caps. Now the
    // reader stops at the second header (the top folder, then the first path
    // 100 deep) and reads none of the other 99,100: counted, not timed.
    let mut a = vec![entry("vrelay-1.0.0/", b'5', "")];
    for i in 0..99_101u32 {
        a.push(deep_dir(&nested(100, &format!("f{i}"))));
    }
    let bytes = archive(&a);
    let began = std::time::Instant::now();
    let (said, work) = inspect_counting(&bytes[..], &LIMITS, TOP);
    eprintln!(
        "99k deep: {} headers in {:?}",
        work.headers.get(),
        began.elapsed()
    );
    let err = said.unwrap_err();
    assert!(err.contains("folders deep"), "{err}");
    assert_eq!(work.headers.get(), 2, "it read on past the first deep path");
}

#[test]
fn more_entries_than_the_cap_are_refused_at_the_first_one_over_with_a_shallow_archive_too() {
    // 70,000 folders in the archive: the reader stops at header 60,001 (the
    // top folder and 60,000 more are the cap) and leaves the other 10,000.
    let mut a = vec![entry("vrelay-1.0.0/", b'5', "")];
    for i in 0..70_000u32 {
        a.push(entry(&format!("vrelay-1.0.0/d{i}/"), b'5', ""));
    }
    let bytes = archive(&a);
    let began = std::time::Instant::now();
    let (said, work) = inspect_counting(&bytes[..], &LIMITS, TOP);
    eprintln!(
        "70k shallow: {} headers in {:?}",
        work.headers.get(),
        began.elapsed()
    );
    let err = said.unwrap_err();
    assert!(err.contains("more than 60000 entries"), "{err}");
    assert_eq!(
        work.headers.get(),
        LIMITS.max_entries + 1,
        "it read past the cap"
    );
}

#[test]
fn paths_and_link_targets_have_a_total_size_cap() {
    let small = Limits {
        max_total_path_bytes: 200,
        ..LIMITS
    };
    // Six entries of about 20 bytes: inside.
    inspect(&archive(&good())[..], &small, TOP).unwrap();
    let mut a = good();
    for i in 0..10 {
        a.push(entry(
            &format!("vrelay-1.0.0/folder-number-{i:04}/"),
            b'5',
            "",
        ));
    }
    let err = inspect(&archive(&a)[..], &small, TOP).unwrap_err();
    assert!(err.contains("add up to more than 200 bytes"), "{err}");
    // Link targets count too.
    let mut a = good();
    for i in 0..10 {
        a.push(entry(
            &format!("vrelay-1.0.0/l{i}"),
            b'2',
            "node_modules/a/index.js/../index.js",
        ));
    }
    let err = inspect(&archive(&a)[..], &small, TOP).unwrap_err();
    assert!(err.contains("add up to more than 200 bytes"), "{err}");
}

#[test]
fn sixty_thousand_paths_sixty_three_deep_are_refused_at_the_first_one() {
    // Under the old 64-deep cap this stayed inside every limit: about 3.8
    // million path components held twice, and as many directory checks. Now
    // the second header refuses it.
    let mut a = vec![entry("vrelay-1.0.0/", b'5', "")];
    for i in 0..60_000u32 {
        a.push(deep_dir(&nested(63, &format!("f{i}"))));
    }
    let bytes = archive(&a);
    let began = std::time::Instant::now();
    let (said, work) = inspect_counting(&bytes[..], &LIMITS, TOP);
    eprintln!(
        "60k x 63 deep: {} headers in {:?}",
        work.headers.get(),
        began.elapsed()
    );
    let err = said.unwrap_err();
    assert!(err.contains("folders deep"), "{err}");
    assert_eq!(work.headers.get(), 2, "it read on past the first deep path");
}

#[test]
fn a_ladder_of_symbolic_links_is_refused_by_its_count_not_walked() {
    // 8,000 links with long targets chained one to the next: each resolves
    // through the rest (up to 40 hops of up to 500 components). The count cap
    // stops it at the 5,001st link, before any of that.
    let long = "a/".repeat(200);
    let mut a = vec![
        entry("vrelay-1.0.0/", b'5', ""),
        entry("vrelay-1.0.0/a/", b'5', ""),
    ];
    for i in 0..8_000u32 {
        a.push(entry(
            &format!("vrelay-1.0.0/l{i}"),
            b'2',
            &format!("{long}l{}", i + 1),
        ));
    }
    let bytes = archive(&a);
    let began = std::time::Instant::now();
    let (said, work) = inspect_counting(&bytes[..], &LIMITS, TOP);
    eprintln!(
        "8,000-link ladder: {} headers, {} steps in {:?}",
        work.headers.get(),
        work.steps.get(),
        began.elapsed()
    );
    let err = said.unwrap_err();
    assert!(err.contains("more than 5000 symbolic links"), "{err}");
    // The top folder, `a/`, and 5,001 links: the reader stops at the first
    // link over the cap, not having read the other 2,999, and has walked none.
    assert_eq!(
        work.headers.get(),
        2 + LIMITS.max_links + 1,
        "it read past the cap"
    );
    assert_eq!(
        work.steps.get(),
        0,
        "it walked links before the count refused them"
    );
    // Exactly at the cap is fine.
    let small = Limits {
        max_links: 3,
        ..LIMITS
    };
    let mut a = good();
    a.truncate(4);
    for i in 0..3 {
        a.push(entry(&format!("vrelay-1.0.0/k{i}"), b'2', "vrelay"));
    }
    inspect(&archive(&a)[..], &small, TOP).unwrap();
    a.push(entry("vrelay-1.0.0/k3", b'2', "vrelay"));
    let err = inspect(&archive(&a)[..], &small, TOP).unwrap_err();
    assert!(err.contains("more than 3 symbolic links"), "{err}");
}

// ---- The worst a link ladder can cost inside the caps -------------------------

/// `levels` rungs of `per_level` links each, in one folder 31 deep. A link on
/// rung `n` points (through 18 round trips of `x/..`, which is as much walking
/// as a 100-byte target, the most a ustar header holds, can ask for) at a link
/// on rung `n + 1`, so resolving a rung-0 link follows `levels - 1` links. The
/// last rung points at nothing in particular. Written rung `levels - 1` first
/// and rung 0 last, so that if any link is refused it is one of the last.
fn ladder(levels: usize, per_level: usize) -> Vec<Vec<u8>> {
    let dir = "vrelay-1.0.0".to_string() + &"/a".repeat(30);
    let walk = "x/../".repeat(18);
    let mut a = vec![entry("vrelay-1.0.0/", b'5', "")];
    for level in (0..levels).rev() {
        for k in 0..per_level {
            let target = if level + 1 < levels {
                format!("{walk}l{}_{}", level + 1, k)
            } else {
                format!("{walk}end")
            };
            a.push(entry(&format!("{dir}/l{level}_{k}"), b'2', &target));
        }
    }
    a
}

/// The most resolution steps (path components walked plus links followed) the
/// worst ladder inside the caps may cost. Counted, not timed: a step count is
/// the same on every machine and under any load. With each link walked once,
/// the accepted ladder costs 391,435 steps and the refused one 385,045 (copies of a path counted); walking
/// each link afresh through its whole chain, as the reader once did, cost
/// 3,953,917 and 3,890,121 (it copied nothing), over five times the bound. The bound is about twice
/// what the reader costs, so that a change to how a step is counted does not
/// trip it, and well under the old reader.
const LADDER_STEP_BOUND: u64 = 750_000;

#[test]
fn the_worst_ladder_inside_the_caps_costs_a_bounded_number_of_steps() {
    let max = LIMITS.max_links as usize;
    // 41 rungs: every rung-0 link follows 40 links, the most allowed.
    let accepted = archive(&ladder(41, max / 41));
    let began = std::time::Instant::now();
    let (said, work) = inspect_counting(&accepted[..], &LIMITS, TOP);
    let steps_accepted = work.steps.get();
    let took_accepted = began.elapsed();
    said.expect("40 hops is inside the cap");
    // 42 rungs: rung 0 follows 41, and is the last thing checked.
    let refused = archive(&ladder(42, max / 42));
    let began = std::time::Instant::now();
    let (said, work) = inspect_counting(&refused[..], &LIMITS, TOP);
    let steps_refused = work.steps.get();
    let took_refused = began.elapsed();
    let err = said.unwrap_err();
    assert!(err.contains("more than 40 symbolic links"), "{err}");
    // The time is only printed.
    eprintln!(
        "ladder accepted: {steps_accepted} steps in {took_accepted:?}; refused: {steps_refused} steps in {took_refused:?}"
    );
    assert!(
        steps_accepted <= LADDER_STEP_BOUND,
        "{steps_accepted} steps (accepted)"
    );
    assert!(
        steps_refused <= LADDER_STEP_BOUND,
        "{steps_refused} steps (refused)"
    );
    // And the work was done: a ladder that is not walked proves nothing.
    assert!(
        steps_accepted > 100_000,
        "{steps_accepted} steps: not walked"
    );
}

#[test]
fn a_link_that_walks_deeper_than_the_depth_cap_is_refused() {
    // 33 folders down from the top is as deep as a path may not be; a target
    // may not go there either, even if it comes back.
    let down = "a/".repeat(LIMITS.max_depth);
    let mut a = good();
    a.push(entry(
        "vrelay-1.0.0/deep",
        b'2',
        &format!("{down}../../vrelay"),
    ));
    refused(&archive(&a), "folders deep");
    // To the cap and back is fine.
    let ok = "a/".repeat(LIMITS.max_depth - 1);
    let mut a = good();
    a.push(entry("vrelay-1.0.0/deep", b'2', &format!("{ok}../vrelay")));
    check(&archive(&a)).unwrap();
}

#[test]
fn a_chain_of_links_is_followed_the_same_number_of_hops_with_or_without_memory() {
    // Each link is resolved once and remembered; what a chain through
    // remembered links costs in hops is what it cost when it was walked afresh.
    let mut a = vec![
        entry("vrelay-1.0.0/", b'5', ""),
        file("vrelay-1.0.0/end", b"x"),
    ];
    for i in 0..40 {
        let to = if i == 39 {
            "end".to_string()
        } else {
            format!("c{}", i + 1)
        };
        a.push(entry(&format!("vrelay-1.0.0/c{i}"), b'2', &to));
    }
    // c0 follows 39 links to reach `end`. A link in front of it follows 40,
    // the most allowed; one more in front of that follows 41.
    check(&archive(&a)).unwrap();
    a.push(entry("vrelay-1.0.0/c-1", b'2', "c0"));
    check(&archive(&a)).unwrap();
    a.push(entry("vrelay-1.0.0/c-2", b'2', "c-1"));
    refused(&archive(&a), "more than 40 symbolic links");
    // A loop of two, and a link to itself, still end.
    for pair in [("x", "y", "y", "x"), ("s", "s", "s", "s")] {
        let mut a = good();
        a.push(entry(&format!("vrelay-1.0.0/{}", pair.0), b'2', pair.2));
        if pair.0 != pair.1 {
            a.push(entry(&format!("vrelay-1.0.0/{}", pair.1), b'2', pair.3));
        }
        refused(&archive(&a), "more than 40 symbolic links");
    }
}

// ---- A remembered link reached by other routes gives the same answer ----------

fn verdict_and_steps(parts: &[Vec<u8>]) -> (Result<Summary, String>, u64) {
    let (said, work) = inspect_counting(&archive(parts)[..], &LIMITS, TOP);
    (said, work.steps.get())
}

/// The verdict of `parts` in the order given and with the entries reversed
/// (which changes which links are resolved first, so which resolutions are
/// remembered and which are cold): it must be the same, and is returned.
fn verdict_either_order(parts: &[Vec<u8>]) -> Result<(), String> {
    let forward = verdict_and_steps(parts).0.map(|_| ());
    let mut reversed = parts.to_vec();
    reversed.reverse();
    let backward = verdict_and_steps(&reversed).0.map(|_| ());
    assert_eq!(
        forward.is_ok(),
        backward.is_ok(),
        "{forward:?} vs {backward:?}"
    );
    forward
}

/// `d` is a link to a folder, and `f` and `g` are links inside it (so `d/f`
/// is `f` reached through a link that is a prefix of its path), both to the
/// file `end` beside the folder. `via` are more links, written `name -> target`.
fn through_a_link(via: &[(&str, &str)]) -> Vec<Vec<u8>> {
    let mut a = vec![
        entry("vrelay-1.0.0/", b'5', ""),
        file("vrelay-1.0.0/a/end", b"x"),
        entry("vrelay-1.0.0/d", b'2', "a/b"),
        entry("vrelay-1.0.0/a/b/f", b'2', "../end"),
        entry("vrelay-1.0.0/a/b/g", b'2', "../end"),
    ];
    for (name, to) in via {
        a.push(entry(&format!("vrelay-1.0.0/{name}"), b'2', to));
    }
    a
}

#[test]
fn a_remembered_link_reached_through_a_prefix_that_is_a_link_gives_the_cold_verdict() {
    // `d/f` is `a/b/f`, which resolves to `a/end`, inside.
    verdict_either_order(&through_a_link(&[
        ("t1", "d/f"),
        ("t2", "d/f"),
        ("t3", "d/g"),
    ]))
    .unwrap();
    // And what is then walked from where it ends is walked from `a/end`, not
    // from the path it was reached by: two `..` get to the top, and `x` is
    // inside; three leave.
    verdict_either_order(&through_a_link(&[("t", "d/f/../../x")])).unwrap();
    for escape in ["d/f/../../../x", "d/f/../../../../x"] {
        let err =
            verdict_either_order(&through_a_link(&[("t", escape), ("u", "d/f")])).unwrap_err();
        assert!(err.contains("leaves its folder"), "{escape}: {err}");
    }
    // Reached again after being remembered, the same: a second link over the
    // same route escapes, whichever is resolved first.
    let err = verdict_either_order(&through_a_link(&[
        ("ok", "d/f"),
        ("bad", "d/f/../../../x"),
        ("ok2", "d/f"),
    ]))
    .unwrap_err();
    assert!(err.contains("leaves its folder"), "{err}");
}

/// A link `deep/er/d` that ends at `a`, which is two folders up from it, so
/// that where it ends and where it stands are different depths: a walk that
/// goes on from the end of a remembered link and one that goes on from the link
/// itself disagree about `..`. `first` goes through it, and then `second`.
fn a_link_that_ends_elsewhere(first: &str, second: &str) -> Vec<Vec<u8>> {
    let mut a = through_a_link(&[]);
    a.push(entry("vrelay-1.0.0/deep/er/d", b'2', "../../a"));
    a.push(entry("vrelay-1.0.0/t1", b'2', first));
    a.push(entry("vrelay-1.0.0/t2", b'2', second));
    a
}

#[test]
fn a_remembered_link_continues_from_where_it_ends_not_from_where_it_stands() {
    // `deep/er/d` ends at `a`. From `a`, two `..` leave the folder (refused);
    // from the link's own place they would not. The first walk remembers the
    // link, the second is a hit; reversed, the second is cold.
    for (first, second) in [
        ("deep/er/d", "deep/er/d/../../x"),
        ("DEEP/er/D", "Deep/ER/d/../../X"),
    ] {
        let err = verdict_either_order(&a_link_that_ends_elsewhere(first, second)).unwrap_err();
        assert!(err.contains("leaves its folder"), "{second}: {err}");
    }
    // One `..` less is inside, in both orders.
    verdict_either_order(&a_link_that_ends_elsewhere("deep/er/d", "deep/er/d/../x")).unwrap();
}

#[test]
fn a_remembered_link_reached_in_another_spelling_gives_the_cold_verdict_at_the_same_cost() {
    // The volume is case-blind, so `D/F` is `d/f`. The remembered resolution is
    // the same one, found, not walked again: the work (steps) of the archive
    // spelled in capitals equals that of the one spelled as written.
    let plain = through_a_link(&[("t1", "d/f"), ("t2", "d/f"), ("t3", "d/g")]);
    let caps = through_a_link(&[("t1", "D/F"), ("t2", "D/F"), ("t3", "D/G")]);
    let (said, steps_plain) = verdict_and_steps(&plain);
    said.unwrap();
    let (said, steps_caps) = verdict_and_steps(&caps);
    said.unwrap();
    assert_eq!(
        steps_plain, steps_caps,
        "a spelling cost extra work: the memory is not folded"
    );
    verdict_either_order(&caps).unwrap();
    // And the escape, in capitals, is refused as it is in lower case.
    for escape in ["D/F/../../../x", "d/F/../../../X"] {
        let err =
            verdict_either_order(&through_a_link(&[("t", escape), ("u", "D/f")])).unwrap_err();
        assert!(err.contains("leaves its folder"), "{escape}: {err}");
    }
}

#[test]
fn links_through_a_remembered_chain_cost_a_few_steps_each_not_the_chain_again() {
    // `f` is the head of a chain 30 links long. Each further link that goes
    // through `f` (by a prefix link, in another spelling) costs the walk of its
    // own target and a copy or two, not 30 links over again.
    let mut base = vec![
        entry("vrelay-1.0.0/", b'5', ""),
        file("vrelay-1.0.0/end", b"x"),
    ];
    for i in 0..30 {
        let to = if i == 29 {
            "end".to_string()
        } else {
            format!("c{}", i + 1)
        };
        base.push(entry(&format!("vrelay-1.0.0/c{i}"), b'2', &to));
    }
    base.push(entry("vrelay-1.0.0/p", b'2', "."));
    let with = |n: usize| {
        let mut a = base.clone();
        for i in 0..n {
            let target = if i % 2 == 0 { "p/c0" } else { "P/C0" };
            a.push(entry(&format!("vrelay-1.0.0/r{i}"), b'2', target));
        }
        verdict_and_steps(&a)
    };
    let (said, one) = with(1);
    said.unwrap();
    let (said, eleven) = with(11);
    said.unwrap();
    let per_link = (eleven - one) / 10;
    assert!(
        per_link <= 12,
        "{per_link} steps for each further link: the chain was walked again"
    );
}
