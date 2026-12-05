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
//! (Plain ustar, and only files, folders and symlinks: see `tarcheck`.)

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
    refused(&archive(&a), "two symbolic links");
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
