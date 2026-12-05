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

//! A release tarball, read before anything is extracted.
//!
//! The tarball's checksum comes from the same release as the tarball, so it
//! proves nothing about who made it, and `tar` would otherwise run on whatever
//! was uploaded every six hours. So the archive is first read here: `gzip -dc`
//! feeds the tar stream to a small reader that looks at every header and
//! refuses the archive, before a byte is written to disk.
//!
//! **The format is narrowed to what leaves nothing to disagree about.** This
//! is a second tar parser, and `/usr/bin/tar` is the first: they must read an
//! archive the same way, or what the reader checked is not what `tar` writes.
//! Every extension (PAX `size` and `GNU.sparse.*`, GNU long names, hard links)
//! is a way for them to differ. So the release is built as plain `ustar` (the
//! packager runs `tar --format ustar`, and refuses to build what does not fit),
//! and this reader accepts **only** ustar headers whose type is a file (`0`), a
//! folder (`5`) or a symlink (`2`), and refuses every other type by that type
//! alone, before it looks at a size: PAX (`x`, `g`), GNU long names (`L`, `K`),
//! sparse files (`S`), hard links (`1`), devices, fifos, contiguous files and
//! anything unknown. With only those, the header's size field is the only
//! thing that moves the cursor through the archive, and a folder or symlink
//! has to say size 0, so the two parsers walk it the same way.
//!
//! Also refused, whatever else is right:
//! - a path that is absolute, has a `..` or a NUL, is over [`MAX_PATH_BYTES`],
//!   or is not under the one top folder (`vrelay-<version>`);
//! - a symlink to an absolute path or an empty one, and a symlink that leaves
//!   the top folder: the whole archive is modelled first (every symlink in
//!   it), and each link's target is resolved through that model, following
//!   chains of links up to [`MAX_LINK_HOPS`] (a longer chain, or a loop, is
//!   refused);
//! - an entry whose path passes through a symlink of the archive (writing
//!   through a link), wherever in the archive that link is;
//! - a setuid or setgid mode;
//! - more than [`MAX_ENTRIES`] entries, a file over [`MAX_FILE_BYTES`], or an
//!   expanded size (what `gzip -dc` produces) over [`MAX_EXPANDED_BYTES`] (a
//!   compression bomb stops at the cap: the reader stops asking);
//! - bytes after the end of the archive, a header whose checksum is wrong or
//!   that is not `ustar`, and anything that is not a gzip file.
//!
//! The caps: the real release holds about 29,000 entries, its largest file is
//! 18 MB and it expands to about 232 MB (pnpm's store of ~600 packages), so
//! the caps are about three times that. Extraction then uses `tar` with
//! `--no-same-owner --no-same-permissions`.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::Result;

/// Most entries a release may hold (the real one has about 29,000).
pub const MAX_ENTRIES: u64 = 100_000;
/// Largest single file (the real one's largest is 18 MB).
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Largest the expanded archive may be (the real one is about 232 MB).
pub const MAX_EXPANDED_BYTES: u64 = 1024 * 1024 * 1024;
/// Longest path or link target.
pub const MAX_PATH_BYTES: usize = 1024;
/// Most symlinks one path may pass through before it is called a loop.
pub const MAX_LINK_HOPS: u32 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_entries: u64,
    pub max_file_bytes: u64,
    pub max_expanded_bytes: u64,
}

pub const LIMITS: Limits = Limits {
    max_entries: MAX_ENTRIES,
    max_file_bytes: MAX_FILE_BYTES,
    max_expanded_bytes: MAX_EXPANDED_BYTES,
};

/// What a clean archive held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub entries: u64,
    pub expanded_bytes: u64,
}

struct Counted<R> {
    inner: R,
    read: u64,
    cap: u64,
}

impl<R: Read> Counted<R> {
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
            got += n;
            self.read += n as u64;
            if self.read > self.cap {
                return Err(format!(
                    "the tarball expands to more than {} bytes",
                    self.cap
                ));
            }
        }
        Ok(true)
    }

    /// Reads and drops `n` bytes.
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

fn octal(field: &[u8]) -> Result<u64> {
    // A base-256 number (high bit set) is for sizes this never accepts.
    if field.first().is_some_and(|b| b & 0x80 != 0) {
        return Err("an entry's size is in a form this reader does not accept".into());
    }
    let s: String = field
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| *b as char)
        .collect();
    let s = s.trim();
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).map_err(|_| format!("a tar header has a bad number: {s:?}"))
}

fn text(field: &[u8]) -> Vec<u8> {
    field.iter().take_while(|b| **b != 0).copied().collect()
}

/// The components of an archive path, refusing what must never be one.
fn components<'a>(raw: &'a [u8], what: &str) -> Result<Vec<&'a [u8]>> {
    let shown = String::from_utf8_lossy(raw).into_owned();
    if raw.is_empty() {
        return Err(format!("the tarball has an entry with an empty {what}"));
    }
    if raw.len() > MAX_PATH_BYTES {
        return Err(format!(
            "the tarball has a {what} over {MAX_PATH_BYTES} bytes"
        ));
    }
    if raw.contains(&0) {
        return Err(format!(
            "the tarball has a {what} with a NUL in it: {shown:?}"
        ));
    }
    if raw[0] == b'/' {
        return Err(format!("the tarball has an absolute {what}: {shown}"));
    }
    let mut out = Vec::new();
    for c in raw.split(|b| *b == b'/') {
        match c {
            b"" | b"." => {}
            b".." => return Err(format!("the tarball has a {what} with `..`: {shown}")),
            c => out.push(c),
        }
    }
    Ok(out)
}

type Path8 = Vec<Vec<u8>>;

fn shown(p: &[Vec<u8>]) -> String {
    p.iter()
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// The archive's symlinks, as a model of the folder `tar` would make.
struct Model {
    top: Vec<u8>,
    /// Each symlink's path and what it says.
    links: HashMap<Path8, Vec<u8>>,
}

impl Model {
    /// Where `path` (a list of components, the first being the top folder)
    /// really is, once every symlink on the way is followed, the last
    /// component's too: the folder it ends in must be inside the top folder at
    /// every step. `hops` counts links followed, across the whole walk.
    fn resolve(&self, start: Path8, rel: &[u8], hops: &mut u32) -> Result<Path8> {
        let mut at = start;
        for c in rel.split(|b| *b == b'/') {
            match c {
                b"" | b"." => continue,
                b".." => {
                    at.pop();
                }
                c => at.push(c.to_vec()),
            }
            if at.first() != Some(&self.top) {
                return Err("leaves its folder".into());
            }
            if let Some(target) = self.links.get(&at) {
                *hops += 1;
                if *hops > MAX_LINK_HOPS {
                    return Err(format!(
                        "passes through more than {MAX_LINK_HOPS} symbolic links (a loop?)"
                    ));
                }
                at.pop();
                at = self.resolve(at, target, hops)?;
            }
        }
        if at.first() != Some(&self.top) {
            return Err("leaves its folder".into());
        }
        Ok(at)
    }
}

struct Entry {
    path: Path8,
}

/// Reads a tar stream and refuses anything unsafe (see the module).
/// `top` is the one folder everything must be inside.
pub fn inspect(stream: impl Read, limits: &Limits, top: &str) -> Result<Summary> {
    let mut r = Counted {
        inner: stream,
        read: 0,
        cap: limits.max_expanded_bytes,
    };
    let top = top.as_bytes();
    let mut entries: Vec<Entry> = Vec::new();
    let mut model = Model {
        top: top.to_vec(),
        links: HashMap::new(),
    };
    let mut block = [0u8; 512];
    // First pass: every header is read (and refused or kept); the symlinks
    // are collected. Nothing is decided about a link until all are known.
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
                String::from_utf8_lossy(&name)
            ));
        }
        let parts = components(&name, "path")?;
        if parts.first().is_none_or(|t| *t != top) {
            return Err(format!(
                "the tarball has {:?} outside the one folder it may hold ({})",
                String::from_utf8_lossy(&name),
                String::from_utf8_lossy(top)
            ));
        }
        let path: Path8 = parts.iter().map(|c| c.to_vec()).collect();
        match kind {
            b'0' | 0 => {
                if size > limits.max_file_bytes {
                    return Err(format!(
                        "the tarball has a file over {} bytes: {}",
                        limits.max_file_bytes,
                        String::from_utf8_lossy(&name)
                    ));
                }
                let padded = size.div_ceil(512) * 512;
                if r.read + padded > r.cap {
                    return Err(format!("the tarball expands to more than {} bytes", r.cap));
                }
                r.skip(padded)?;
            }
            // A folder and a symlink have no data: a size here would make
            // `tar` and this reader walk the archive differently.
            b'5' | b'2' => {
                if size != 0 {
                    return Err(format!(
                        "the tarball has a folder or symbolic link with a size: {}",
                        String::from_utf8_lossy(&name)
                    ));
                }
                if kind == b'2' {
                    if link.is_empty() || link.len() > MAX_PATH_BYTES || link.contains(&0) {
                        return Err(format!(
                            "the tarball has a symbolic link with a bad target: {}",
                            String::from_utf8_lossy(&name)
                        ));
                    }
                    if link[0] == b'/' {
                        return Err(format!(
                            "the tarball has a symbolic link to an absolute path: {} -> {}",
                            String::from_utf8_lossy(&name),
                            String::from_utf8_lossy(&link)
                        ));
                    }
                    if model.links.insert(path.clone(), link).is_some() {
                        return Err(format!(
                            "the tarball has two symbolic links at {}",
                            String::from_utf8_lossy(&name)
                        ));
                    }
                }
            }
            _ => unreachable!("the types were narrowed above"),
        }
        entries.push(Entry { path });
    }

    // Second pass, over the whole model.
    // 1. No entry is written through a symlink: no proper prefix of its path
    //    is a link of the archive, wherever the link came in the stream.
    for e in &entries {
        for end in 1..e.path.len() {
            if model.links.contains_key(&e.path[..end]) {
                return Err(format!(
                    "the tarball writes {} through the symbolic link {}",
                    shown(&e.path),
                    shown(&e.path[..end])
                ));
            }
        }
    }
    // 2. Every link, chains included, ends inside the folder.
    for (path, target) in &model.links {
        let mut hops = 0;
        let parent: Path8 = path[..path.len() - 1].to_vec();
        model.resolve(parent, target, &mut hops).map_err(|why| {
            format!(
                "the tarball has a symbolic link that {why}: {} -> {}",
                shown(path),
                String::from_utf8_lossy(target)
            )
        })?;
    }
    Ok(Summary {
        entries: entries.len() as u64,
        expanded_bytes: r.read,
    })
}

/// [`inspect`] for a `.tar.gz` file, decompressed by the system's `gzip`.
pub fn inspect_file(path: &Path, limits: &Limits, top: &str) -> Result<Summary> {
    let mut magic = [0u8; 2];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    if magic != [0x1f, 0x8b] {
        return Err(format!("{} is not a gzip file", path.display()));
    }
    let mut child = Command::new("/usr/bin/gzip")
        .arg("-dc")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run gzip: {e}"))?;
    let out = child.stdout.take().expect("piped");
    let result = inspect(out, limits, top);
    if result.is_err() {
        // Stop it producing more.
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| format!("wait for gzip: {e}"))?;
    let summary = result?;
    if !status.success() {
        let mut why = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut why);
        }
        return Err(format!("gzip could not read the tarball: {}", why.trim()));
    }
    Ok(summary)
}
