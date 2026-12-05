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

//! A release tarball: read once, validated, then written by the same code.
//!
//! The tarball's checksum comes from the same release as the tarball, so it
//! proves nothing about who made it. `vrelay update` therefore never hands it to
//! `tar`: checking an archive with one parser and unpacking it with another
//! only works while the two read every archive the same way, and three rounds of
//! review found three ways (PAX headers, sparse files and hard links, a file
//! named with a trailing `/`, case folding) in which they did not. This module
//! is the only reader. The gzip stream (decompressed by `gzip -dc`, which has no
//! path semantics) goes through it once; it builds the whole entry list and
//! validates the whole model; and only then does it write, from the very entries
//! it validated, into a fresh folder.
//!
//! **What it accepts.** Plain `ustar` headers (the packager runs `tar --format
//! ustar`), and only three entry types: a file (`0`), a folder (`5`) and a
//! symlink (`2`). Every other type (PAX `x` and `g`, GNU `L`, `K` and `S`, hard
//! links, devices, fifos, contiguous files, anything unknown) is refused by its
//! type alone, before a size is looked at. A folder or symlink must say size 0.
//!
//! **Names.** A path or link target must be printable ASCII (the release's names
//! are; non-ASCII names are where Unicode normalisation makes two names one on
//! some volumes). A path must be relative, with no empty, `.` or `..` component
//! and no NUL; a file or symlink name must not end in `/`; everything is under
//! the one top folder (`vrelay-<version>`). Duplicate paths, and links, are
//! compared ASCII-case-folded, because the default macOS volume is
//! case-insensitive: two entries whose folded paths are the same, a link to
//! `B` that is really `b`, and so on, are decided as the volume will see them.
//!
//! **Symlinks.** Decided over the whole archive: every link is collected, each
//! target is resolved through that model (chains followed, up to
//! [`MAX_LINK_HOPS`]), and a link that leaves the top folder, an absolute or
//! empty target, a loop, two links at one path, and any entry whose path passes
//! through a link of the archive are refused.
//!
//! **Limits.** [`MAX_ENTRIES`] entries, [`MAX_DEPTH`] path components,
//! [`MAX_LINKS`] symbolic links, [`MAX_TOTAL_PATH_BYTES`] of paths and link
//! targets together,
//! [`MAX_FILE_BYTES`] a file, [`MAX_EXPANDED_BYTES`] expanded (a compression
//! bomb stops at the cap), [`MAX_PATH_BYTES`] a path, no setuid or setgid
//! mode, no data after the end. The first three bound what the reader holds in
//! memory and creates on disk before the signature is checked: a 600 KB
//! archive of 99,000 folders 100 deep cost 900 MB and 26 s under the old cap.
//! The real release has about 29,000 entries, 18 MB in its largest file and
//! expands to about 200 MB.
//!
//! **Writing is safe by construction, not by the model alone.** Into a fresh
//! folder: every folder first, then every file, then every symlink. While files
//! are written no link exists in the tree, so no write can go through one, and
//! each file is opened `O_CREAT|O_EXCL|O_NOFOLLOW` with its final mode and never
//! overwrites anything; a symlink is made last and fails if anything is there.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::Result;

/// Most entries a release may hold: twice what the real one has (29,198 at
/// 0.1.0).
pub const MAX_ENTRIES: u64 = 60_000;
/// Most components in a path, the top folder included (the real one's deepest
/// is 14).
pub const MAX_DEPTH: usize = 32;
/// Most symbolic links: four times the real package's 1,237. Every link is
/// resolved against the others (up to [`MAX_LINK_HOPS`] hops each), so their
/// number bounds that work.
pub const MAX_LINKS: u64 = 5_000;
/// Most bytes of paths and link targets in all (the real one has 3.2 million;
/// this is 8 MiB).
pub const MAX_TOTAL_PATH_BYTES: u64 = 8 * 1024 * 1024;
/// Largest single file (the real one's largest is 18 MB).
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Largest the expanded archive may be (the real one is about 200 MB).
pub const MAX_EXPANDED_BYTES: u64 = 1024 * 1024 * 1024;
/// Longest path or link target.
pub const MAX_PATH_BYTES: usize = 1024;
/// Most symlinks one path may pass through before it is called a loop.
pub const MAX_LINK_HOPS: u32 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_entries: u64,
    pub max_depth: usize,
    pub max_links: u64,
    pub max_total_path_bytes: u64,
    pub max_file_bytes: u64,
    pub max_expanded_bytes: u64,
}

pub const LIMITS: Limits = Limits {
    max_entries: MAX_ENTRIES,
    max_depth: MAX_DEPTH,
    max_links: MAX_LINKS,
    max_total_path_bytes: MAX_TOTAL_PATH_BYTES,
    max_file_bytes: MAX_FILE_BYTES,
    max_expanded_bytes: MAX_EXPANDED_BYTES,
};

/// What a clean archive held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub entries: u64,
    pub expanded_bytes: u64,
}

/// What an entry is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// `size` bytes at `offset` of the decompressed stream.
    File {
        size: u64,
        offset: u64,
        exec: bool,
    },
    Dir,
    Link {
        target: Vec<u8>,
    },
}

/// One entry: its path (the components, the first the top folder) and kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: Vec<Vec<u8>>,
    pub kind: Kind,
}

/// A validated archive.
#[derive(Debug)]
pub struct Archive {
    pub entries: Vec<Entry>,
    pub expanded_bytes: u64,
}

struct Counted<'a, R> {
    inner: R,
    read: u64,
    cap: u64,
    /// Every byte read is also written here, so the data can be read again.
    spool: Option<&'a mut std::fs::File>,
}

impl<R: Read> Counted<'_, R> {
    fn add(&mut self, bytes: &[u8]) -> Result<()> {
        self.read += bytes.len() as u64;
        if self.read > self.cap {
            return Err(format!(
                "the tarball expands to more than {} bytes",
                self.cap
            ));
        }
        if let Some(s) = self.spool.as_mut() {
            s.write_all(bytes)
                .map_err(|e| format!("writing the unpacking spool: {e}"))?;
        }
        Ok(())
    }

    /// Exactly `buf.len()` bytes, or `Ok(false)` at a clean end of stream.
    fn block(&mut self, buf: &mut [u8]) -> Result<bool> {
        let mut got = 0;
        while got < buf.len() {
            let n = self
                .inner
                .read(&mut buf[got..])
                .map_err(|e| format!("reading the tarball: {e}"))?;
            if n == 0 {
                return if got == 0 {
                    Ok(false)
                } else {
                    Err("the tarball ends in the middle of an entry".into())
                };
            }
            self.add(&buf[got..got + n])?;
            got += n;
        }
        Ok(true)
    }

    /// Reads (and, with a spool, keeps) `n` bytes of data.
    fn skip(&mut self, mut n: u64) -> Result<()> {
        let mut buf = [0u8; 8192];
        while n > 0 {
            let take = n.min(buf.len() as u64) as usize;
            if !self.block(&mut buf[..take])? {
                return Err("the tarball ends in the middle of an entry".into());
            }
            n -= take as u64;
        }
        Ok(())
    }
}

/// A header number: octal digits (after any leading spaces), then NUL or space
/// padding and nothing else. Anything other than that is refused, so this
/// reads exactly what a strict reader reads and no more.
fn octal(field: &[u8]) -> Result<u64> {
    let bad = || "a tar header has a number that is not plain octal".to_string();
    let mut i = 0;
    while field.get(i) == Some(&b' ') {
        i += 1;
    }
    let start = i;
    while field.get(i).is_some_and(|b| (b'0'..=b'7').contains(b)) {
        i += 1;
    }
    let digits = &field[start..i];
    if digits.is_empty() || digits.len() > 20 {
        return Err(bad());
    }
    if !field[i..].iter().all(|b| *b == 0 || *b == b' ') {
        return Err(bad());
    }
    u64::from_str_radix(std::str::from_utf8(digits).expect("digits"), 8).map_err(|_| bad())
}

fn text(field: &[u8]) -> Vec<u8> {
    field.iter().take_while(|b| **b != 0).copied().collect()
}

fn fold(c: &[u8]) -> Vec<u8> {
    c.to_ascii_lowercase()
}

fn shown(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).into_owned()
}

/// Printable ASCII only: the one alphabet in which two spellings are never
/// the same name on some volume.
fn ascii(raw: &[u8], what: &str) -> Result<()> {
    if raw.iter().any(|b| !(0x20..=0x7e).contains(b)) {
        return Err(format!(
            "the tarball has a {what} that is not plain ASCII: {:?}",
            shown(raw)
        ));
    }
    Ok(())
}

/// The components of an entry's path, refusing what must never be one.
fn entry_path(raw: &[u8], dir: bool, max_depth: usize) -> Result<Vec<Vec<u8>>> {
    if raw.is_empty() {
        return Err("the tarball has an entry with an empty path".into());
    }
    if raw.len() > MAX_PATH_BYTES {
        return Err(format!(
            "the tarball has a path over {MAX_PATH_BYTES} bytes"
        ));
    }
    if raw.contains(&0) {
        return Err(format!(
            "the tarball has a path with a NUL in it: {:?}",
            shown(raw)
        ));
    }
    ascii(raw, "path")?;
    if raw[0] == b'/' {
        return Err(format!("the tarball has an absolute path: {}", shown(raw)));
    }
    let body = match raw.strip_suffix(b"/") {
        Some(b) if dir => b,
        Some(_) => {
            return Err(format!(
                "the tarball has a file or symbolic link whose name ends in a slash: {}",
                shown(raw)
            ))
        }
        None => raw,
    };
    let mut out = Vec::new();
    for c in body.split(|b| *b == b'/') {
        match c {
            b"" => {
                return Err(format!(
                    "the tarball has an empty path component: {}",
                    shown(raw)
                ))
            }
            b"." => return Err(format!("the tarball has a path with `.`: {}", shown(raw))),
            b".." => return Err(format!("the tarball has a path with `..`: {}", shown(raw))),
            c => out.push(c.to_vec()),
        }
        if out.len() > max_depth {
            return Err(format!(
                "the tarball has a path more than {max_depth} folders deep: {}",
                shown(&raw[..raw.len().min(80)])
            ));
        }
    }
    Ok(out)
}

type Path8 = Vec<Vec<u8>>;

fn show_path(p: &[Vec<u8>]) -> String {
    p.iter().map(|c| shown(c)).collect::<Vec<_>>().join("/")
}

fn fold_path(p: &[Vec<u8>]) -> Path8 {
    p.iter().map(|c| fold(c)).collect()
}

/// The archive's symlinks, as a model of the folder the volume will hold. Every
/// path in it is ASCII-case-folded.
struct Model {
    top: Vec<u8>,
    /// Each symlink's folded path and what it says.
    links: HashMap<Path8, Vec<u8>>,
    /// No resolved path goes deeper than this many components.
    max_depth: usize,
    /// Each link already resolved, by its folded path: where its target ends
    /// up, and how many links were followed to get there. So every link is
    /// walked once, however many others pass through it.
    done: std::cell::RefCell<HashMap<Path8, (Path8, u32)>>,
    work: std::rc::Rc<Work>,
}

/// What the reader has done, counted for tests (a test that bounds work by the
/// clock flakes on a busy machine; one that bounds a count does not). In a
/// production build it has no fields and every method is empty: the unit tests
/// that read it are in this crate and see `cfg(test)`.
#[derive(Debug, Default)]
pub(crate) struct Work {
    /// Resolution steps: one for each path component walked, one for each
    /// link followed, and one for each whole path copied (a copy is up to the
    /// depth cap, 32, component allocations: a constant factor on a step, so
    /// it is counted once, not by its length).
    #[cfg(test)]
    pub(crate) steps: std::cell::Cell<u64>,
    /// Entry headers read (the two zero blocks that end an archive are not
    /// entries).
    #[cfg(test)]
    pub(crate) headers: std::cell::Cell<u64>,
}

impl Work {
    #[inline]
    fn step(&self) {
        #[cfg(test)]
        self.steps.set(self.steps.get() + 1);
    }

    #[inline]
    fn header(&self) {
        #[cfg(test)]
        self.headers.set(self.headers.get() + 1);
    }
}

impl Model {
    /// Where `rel`, taken from the folder `start` (folded, the first component
    /// being the top folder), really is, once every symlink on the way is
    /// followed, the last component's too. Every step must stay inside the top
    /// folder, and no deeper than `max_depth`. `hops` counts links followed
    /// across the whole walk; `nest` how many links deep this walk is inside
    /// others (a loop would never end otherwise).
    fn resolve(&self, start: Path8, rel: &[u8], hops: &mut u32, nest: u32) -> Result<Path8> {
        let too_many =
            || format!("passes through more than {MAX_LINK_HOPS} symbolic links (a loop?)");
        let mut at = start;
        for c in rel.split(|b| *b == b'/') {
            match c {
                b"" | b"." => continue,
                b".." => {
                    at.pop();
                }
                c => at.push(fold(c)),
            }
            self.work.step();
            if at.first() != Some(&self.top) {
                return Err("leaves its folder".into());
            }
            if at.len() > self.max_depth {
                return Err(format!("goes more than {} folders deep", self.max_depth));
            }
            let Some(target) = self.links.get(&at) else {
                continue;
            };
            let known = self.done.borrow().get(&at).cloned();
            let (end, used) = match known {
                Some(k) => {
                    // The copy of the remembered path.
                    self.work.step();
                    k
                }
                None => {
                    if nest >= MAX_LINK_HOPS {
                        return Err(too_many());
                    }
                    let mut inner = 0;
                    let mut parent = at.clone();
                    parent.pop();
                    let end = self.resolve(parent, target, &mut inner, nest + 1)?;
                    self.done
                        .borrow_mut()
                        .insert(at.clone(), (end.clone(), inner));
                    // Three copies: the parent, the key and the remembered path.
                    for _ in 0..3 {
                        self.work.step();
                    }
                    (end, inner)
                }
            };
            self.work.step();
            *hops += 1 + used;
            if *hops > MAX_LINK_HOPS {
                return Err(too_many());
            }
            at = end;
        }
        if at.first() != Some(&self.top) {
            return Err("leaves its folder".into());
        }
        Ok(at)
    }
}

/// Reads a tar stream into a validated [`Archive`], refusing anything unsafe
/// (see the module). `top` is the one folder everything must be inside. With a
/// `spool`, every byte read is also written to it, so [`unpack`] can read the
/// file data from it afterwards.
pub fn read_archive(
    stream: impl Read,
    limits: &Limits,
    top: &str,
    spool: Option<&mut std::fs::File>,
) -> Result<Archive> {
    read_archive_counting(stream, limits, top, spool, Default::default())
}

/// [`read_archive`], adding the work it does to `work`.
fn read_archive_counting(
    stream: impl Read,
    limits: &Limits,
    top: &str,
    spool: Option<&mut std::fs::File>,
    work: std::rc::Rc<Work>,
) -> Result<Archive> {
    let mut r = Counted {
        inner: stream,
        read: 0,
        cap: limits.max_expanded_bytes,
        spool,
    };
    let top = top.as_bytes();
    let mut entries: Vec<Entry> = Vec::new();
    let mut seen: HashSet<Path8> = HashSet::new();
    let mut path_bytes = 0u64;
    let mut link_count = 0u64;
    let mut model = Model {
        top: fold(top),
        links: HashMap::new(),
        max_depth: limits.max_depth,
        done: Default::default(),
        work: work.clone(),
    };
    let mut block = [0u8; 512];
    // First pass: every header is read (and refused or kept); nothing is
    // decided about a link until all are known.
    loop {
        if !r.block(&mut block)? {
            break;
        }
        if block.iter().all(|b| *b == 0) {
            // The end: only zeros may follow.
            let mut rest = [0u8; 4096];
            loop {
                let n = r
                    .inner
                    .read(&mut rest)
                    .map_err(|e| format!("reading the tarball: {e}"))?;
                if n == 0 {
                    break;
                }
                r.read += n as u64;
                if r.read > r.cap {
                    return Err(format!("the tarball expands to more than {} bytes", r.cap));
                }
                if rest[..n].iter().any(|b| *b != 0) {
                    return Err("the tarball has data after its end".into());
                }
            }
            break;
        }
        work.header();
        // The checksum: the sum of the header with its own field as spaces.
        let want = octal(&block[148..156])
            .map_err(|_| "the file is not a tar archive (a header is not one)".to_string())?;
        let have: u64 = block
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    *b as u64
                }
            })
            .sum();
        if want != have {
            return Err("the file is not a tar archive (a header's checksum is wrong)".into());
        }
        // Plain ustar, and only three kinds of entry, decided by the type
        // alone, before any size is looked at.
        if &block[257..263] != b"ustar\0" || &block[263..265] != b"00" {
            return Err(
                "the tarball is not plain ustar (a header has another magic): the release is \
                 built as ustar"
                    .into(),
            );
        }
        let kind = block[156];
        match kind {
            b'0' | 0 | b'5' | b'2' => {}
            b'x' | b'g' => {
                return Err("the tarball has a PAX header, which a release never holds".into())
            }
            b'L' | b'K' => {
                return Err(
                    "the tarball has a GNU long-name header, which a release never holds".into(),
                )
            }
            b'S' => return Err("the tarball has a sparse file, which a release never holds".into()),
            b'1' => return Err("the tarball has a hard link, which a release never holds".into()),
            b'3' | b'4' | b'6' => return Err("the tarball has a device or fifo".into()),
            other => {
                return Err(format!(
                    "the tarball has an entry of a type this does not accept ({:?})",
                    other as char
                ))
            }
        }
        let size = octal(&block[124..136])?;
        let mut name = text(&block[0..100]);
        let prefix = text(&block[345..500]);
        if !prefix.is_empty() {
            name = [prefix.as_slice(), b"/", name.as_slice()].concat();
        }
        let link = text(&block[157..257]);
        if entries.len() as u64 >= limits.max_entries {
            return Err(format!(
                "the tarball holds more than {} entries",
                limits.max_entries
            ));
        }
        let mode = octal(&block[100..108])?;
        if mode & 0o6000 != 0 {
            return Err(format!(
                "the tarball has an entry with a setuid or setgid mode: {}",
                shown(&name)
            ));
        }
        path_bytes += name.len() as u64 + link.len() as u64;
        if path_bytes > limits.max_total_path_bytes {
            return Err(format!(
                "the tarball's paths and link targets add up to more than {} bytes",
                limits.max_total_path_bytes
            ));
        }
        let path = entry_path(&name, kind == b'5', limits.max_depth)?;
        if path.first().is_none_or(|t| t.as_slice() != top) {
            return Err(format!(
                "the tarball has {:?} outside the one folder it may hold ({})",
                shown(&name),
                shown(top)
            ));
        }
        // The same path twice, as the volume will see it.
        if !seen.insert(fold_path(&path)) {
            return Err(format!(
                "the tarball has two entries at the same path (compared without regard to \
                 case): {}",
                show_path(&path)
            ));
        }
        let entry_kind = match kind {
            b'0' | 0 => {
                if size > limits.max_file_bytes {
                    return Err(format!(
                        "the tarball has a file over {} bytes: {}",
                        limits.max_file_bytes,
                        shown(&name)
                    ));
                }
                let padded = size.div_ceil(512) * 512;
                if r.read + padded > r.cap {
                    return Err(format!("the tarball expands to more than {} bytes", r.cap));
                }
                let offset = r.read;
                r.skip(padded)?;
                Kind::File {
                    size,
                    offset,
                    exec: mode & 0o111 != 0,
                }
            }
            // A folder and a symlink have no data: a size here would make two
            // readers walk the archive differently.
            b'5' | b'2' => {
                if size != 0 {
                    return Err(format!(
                        "the tarball has a folder or symbolic link with a size: {}",
                        shown(&name)
                    ));
                }
                if kind == b'5' {
                    Kind::Dir
                } else {
                    if link.is_empty() || link.len() > MAX_PATH_BYTES || link.contains(&0) {
                        return Err(format!(
                            "the tarball has a symbolic link with a bad target: {}",
                            shown(&name)
                        ));
                    }
                    link_count += 1;
                    if link_count > limits.max_links {
                        return Err(format!(
                            "the tarball holds more than {} symbolic links",
                            limits.max_links
                        ));
                    }
                    ascii(&link, "symbolic link target")?;
                    if link[0] == b'/' {
                        return Err(format!(
                            "the tarball has a symbolic link to an absolute path: {} -> {}",
                            shown(&name),
                            shown(&link)
                        ));
                    }
                    model.links.insert(fold_path(&path), link.clone());
                    Kind::Link { target: link }
                }
            }
            _ => unreachable!("the types were narrowed above"),
        };
        entries.push(Entry {
            path,
            kind: entry_kind,
        });
    }

    // Second pass, over the whole model (all of it folded).
    // 1. No entry is written through a symlink: no proper prefix of its path
    //    is a link of the archive, wherever the link came in the stream.
    // (Only prefixes as long as some link is can be one: the rest are not
    // looked up.)
    let link_depths: HashSet<usize> = model.links.keys().map(|p| p.len()).collect();
    for e in &entries {
        let folded = fold_path(&e.path);
        for end in 1..folded.len() {
            if !link_depths.contains(&end) {
                continue;
            }
            if model.links.contains_key(&folded[..end]) {
                return Err(format!(
                    "the tarball writes {} through the symbolic link {}",
                    show_path(&e.path),
                    show_path(&e.path[..end])
                ));
            }
        }
    }
    // 2. Every link, chains included, ends inside the folder.
    for e in &entries {
        let Kind::Link { target } = &e.kind else {
            continue;
        };
        let mut hops = 0;
        let parent = fold_path(&e.path[..e.path.len() - 1]);
        model.resolve(parent, target, &mut hops, 0).map_err(|why| {
            format!(
                "the tarball has a symbolic link that {why}: {} -> {}",
                show_path(&e.path),
                shown(target)
            )
        })?;
    }
    Ok(Archive {
        entries,
        expanded_bytes: r.read,
    })
}

/// [`read_archive`] without keeping anything: is this archive acceptable?
pub fn inspect(stream: impl Read, limits: &Limits, top: &str) -> Result<Summary> {
    let a = read_archive(stream, limits, top, None)?;
    Ok(Summary {
        entries: a.entries.len() as u64,
        expanded_bytes: a.expanded_bytes,
    })
}

/// [`inspect`], and what the reader did on the way (see [`Work`]), whether or
/// not it accepted the archive.
#[cfg(test)]
pub(crate) fn inspect_counting(
    stream: impl Read,
    limits: &Limits,
    top: &str,
) -> (Result<Summary>, std::rc::Rc<Work>) {
    let work = std::rc::Rc::new(Work::default());
    let r = read_archive_counting(stream, limits, top, None, work.clone()).map(|a| Summary {
        entries: a.entries.len() as u64,
        expanded_bytes: a.expanded_bytes,
    });
    (r, work)
}

/// Makes `path` (relative to `dest`, each component) a folder, creating the
/// ones that are not there. Nothing is followed: during this phase there is no
/// link in the tree, and anything that is not a folder is an error.
fn ensure_dirs(dest: &Path, comps: &[Vec<u8>]) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let mut at = dest.to_path_buf();
    for c in comps {
        at.push(std::ffi::OsStr::from_bytes(c));
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(format!("{} is in the way of a folder", at.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::DirBuilder::new()
                    .mode(0o755)
                    .create(&at)
                    .map_err(|e| format!("create {}: {e}", at.display()))?;
            }
            Err(e) => return Err(format!("read {}: {e}", at.display())),
        }
    }
    Ok(())
}

/// Writes a validated archive into `dest`, which must be an empty folder, with
/// the file data read from `spool` (what [`read_archive`] was given). Folders
/// first, then files, then symlinks, so that no link exists while a file is
/// written; every file is created `O_EXCL|O_NOFOLLOW` with its final mode, and
/// nothing is ever overwritten.
pub fn unpack(archive: &Archive, spool: &std::fs::File, dest: &Path) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    if std::fs::read_dir(dest)
        .map_err(|e| format!("read {}: {e}", dest.display()))?
        .next()
        .is_some()
    {
        return Err(format!("{} is not empty", dest.display()));
    }
    let on_disk = |p: &[Vec<u8>]| -> PathBuf {
        let mut at = dest.to_path_buf();
        for c in p {
            at.push(std::ffi::OsStr::from_bytes(c));
        }
        at
    };
    // 1. Folders, and the folders every entry sits in.
    for e in &archive.entries {
        match e.kind {
            Kind::Dir => ensure_dirs(dest, &e.path)?,
            _ => ensure_dirs(dest, &e.path[..e.path.len() - 1])?,
        }
    }
    // 2. Files.
    let mut buf = vec![0u8; 1 << 16];
    for e in &archive.entries {
        let Kind::File { size, offset, exec } = e.kind else {
            continue;
        };
        let path = on_disk(&e.path);
        let mode = if exec { 0o755 } else { 0o644 };
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            // O_CREAT | O_EXCL: nothing is overwritten and a link is not followed.
            .create_new(true)
            .mode(mode)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|e| format!("create {}: {e}", path.display()))?;
        f.set_permissions(std::fs::Permissions::from_mode(mode))
            .map_err(|e| format!("chmod {}: {e}", path.display()))?;
        let mut done = 0u64;
        while done < size {
            let n = (size - done).min(buf.len() as u64) as usize;
            spool
                .read_exact_at(&mut buf[..n], offset + done)
                .map_err(|e| format!("reading the unpacking spool: {e}"))?;
            f.write_all(&buf[..n])
                .map_err(|e| format!("write {}: {e}", path.display()))?;
            done += n as u64;
        }
    }
    // 3. Symlinks, last.
    for e in &archive.entries {
        let Kind::Link { target } = &e.kind else {
            continue;
        };
        let path = on_disk(&e.path);
        std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(target), &path)
            .map_err(|e| format!("link {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Removes the spool when dropped.
struct Spool(PathBuf);

impl Drop for Spool {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Runs `gzip -dc <path>` (program `gzip`) and hands its output to `with`.
fn through_gzip<T>(
    gzip: &Path,
    path: &Path,
    with: impl FnOnce(&mut dyn Read) -> Result<T>,
) -> Result<T> {
    let mut magic = [0u8; 2];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    if magic != [0x1f, 0x8b] {
        return Err(format!("{} is not a gzip file", path.display()));
    }
    let mut child = Command::new(gzip)
        .arg("-dc")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run gzip: {e}"))?;
    let mut out = child.stdout.take().expect("piped");
    let result = with(&mut out);
    if result.is_err() {
        // Stop it producing more.
        let _ = child.kill();
    }
    drop(out);
    let status = child.wait().map_err(|e| format!("wait for gzip: {e}"))?;
    let value = result?;
    if !status.success() {
        let mut why = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut why);
        }
        return Err(format!("gzip could not read the tarball: {}", why.trim()));
    }
    Ok(value)
}

/// [`inspect`] for a `.tar.gz` file, decompressed by the system's `gzip`.
pub fn inspect_file(path: &Path, limits: &Limits, top: &str) -> Result<Summary> {
    through_gzip(Path::new(GZIP), path, |r| inspect(r, limits, top))
}

/// Where `gzip` is.
pub const GZIP: &str = "/usr/bin/gzip";

/// Unpacks a `.tar.gz` into `dest` (an empty folder): `gzip -dc` feeds the
/// stream to [`read_archive`] once, which validates all of it, spooling what it
/// reads to a private file beside `dest`; then [`unpack`] writes from that. No
/// other program touches the archive.
pub fn unpack_file(path: &Path, dest: &Path, limits: &Limits, top: &str) -> Result<Summary> {
    unpack_file_with(Path::new(GZIP), path, dest, limits, top)
}

/// [`unpack_file`] with the `gzip` program given (tests give a stand-in).
pub fn unpack_file_with(
    gzip: &Path,
    path: &Path,
    dest: &Path,
    limits: &Limits,
    top: &str,
) -> Result<Summary> {
    let spool_path = dest
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".tar-spool-{}", std::process::id()));
    let mut spool = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&spool_path)
        .map_err(|e| format!("create {}: {e}", spool_path.display()))?;
    let _spool = Spool(spool_path);
    let archive = through_gzip(gzip, path, |r| {
        read_archive(r, limits, top, Some(&mut spool))
    })?;
    unpack(&archive, &spool, dest)?;
    Ok(Summary {
        entries: archive.entries.len() as u64,
        expanded_bytes: archive.expanded_bytes,
    })
}
