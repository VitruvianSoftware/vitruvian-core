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
//! refuses the archive, before a byte is written to disk, if it holds:
//!
//! - a path that is absolute, has a `..` or `\0`, is over [`MAX_PATH_BYTES`],
//!   or is not under the one top folder (`vrelay-<version>`);
//! - a symlink whose target is absolute, empty, or leaves the top folder
//!   once resolved from where the link sits; a hard link whose target is not
//!   a path inside the top folder;
//! - anything written *through* a symlink the archive made earlier;
//! - a device, a fifo, an entry of a type this does not know, or a mode with
//!   a setuid or setgid bit;
//! - more than [`MAX_ENTRIES`] entries, a file over [`MAX_FILE_BYTES`], or an
//!   expanded size (what `gzip -dc` produces) over [`MAX_EXPANDED_BYTES`]
//!   (a compression bomb stops at the cap: the reader stops asking);
//! - bytes after the end of the archive, a header whose checksum is wrong, or
//!   anything that is not a gzip file.
//!
//! The caps: the real release holds about 29,000 entries, its largest file is
//! 18 MB and it expands to about 232 MB (pnpm's store of ~600 packages), so
//! the caps are about three times that. Extraction then uses `tar` with
//! `--no-same-owner --no-same-permissions`, which refuses unsafe paths of its
//! own accord as well; this reader is what makes that a second line.
//!
//! Handled: ustar (with prefix), GNU long names (`L`, `K`), pax headers (`x`,
//! `g`: `path`, `linkpath` and `size` are honoured, the rest ignored).

use std::collections::HashSet;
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
/// Largest pax or GNU long-name header read.
const MAX_META_BYTES: u64 = 64 * 1024;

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

/// What a pax header says, the keys that matter.
#[derive(Default)]
struct Pax {
    path: Option<Vec<u8>>,
    linkpath: Option<Vec<u8>>,
    size: Option<u64>,
}

fn parse_pax(data: &[u8], into: &mut Pax) -> Result<()> {
    let mut rest = data;
    while !rest.is_empty() {
        let sp = rest
            .iter()
            .position(|b| *b == b' ')
            .ok_or("a pax header is damaged")?;
        let len: usize = std::str::from_utf8(&rest[..sp])
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or("a pax header is damaged")?;
        if len <= sp + 1 || len > rest.len() || rest[len - 1] != b'\n' {
            return Err("a pax header is damaged".into());
        }
        let record = &rest[sp + 1..len - 1];
        rest = &rest[len..];
        let Some(eq) = record.iter().position(|b| *b == b'=') else {
            continue;
        };
        let (key, value) = (&record[..eq], &record[eq + 1..]);
        match key {
            b"path" => into.path = Some(value.to_vec()),
            b"linkpath" => into.linkpath = Some(value.to_vec()),
            b"size" => {
                into.size = Some(
                    std::str::from_utf8(value)
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .ok_or("a pax size is not a number")?,
                )
            }
            _ => {}
        }
    }
    Ok(())
}

fn read_meta<R: Read>(r: &mut Counted<R>, size: u64) -> Result<Vec<u8>> {
    if size > MAX_META_BYTES {
        return Err("a tar header's extension is unreasonably large".into());
    }
    let padded = size.div_ceil(512) * 512;
    let mut buf = vec![0u8; padded as usize];
    if padded > 0 && !r.block(&mut buf)? {
        return Err("the tarball ends in the middle of an entry".into());
    }
    buf.truncate(size as usize);
    Ok(buf)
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

/// Reads a tar stream and refuses anything unsafe (see the module).
/// `top` is the one folder everything must be inside.
pub fn inspect(stream: impl Read, limits: &Limits, top: &str) -> Result<Summary> {
    let mut r = Counted {
        inner: stream,
        read: 0,
        cap: limits.max_expanded_bytes,
    };
    let top = top.as_bytes();
    let mut entries = 0u64;
    let mut links: HashSet<Vec<Vec<u8>>> = HashSet::new();
    let mut pax = Pax::default();
    let mut long_name: Option<Vec<u8>> = None;
    let mut long_link: Option<Vec<u8>> = None;
    let mut block = [0u8; 512];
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
        let kind = block[156];
        let mut size = octal(&block[124..136])?;
        match kind {
            b'x' => {
                let data = read_meta(&mut r, size)?;
                parse_pax(&data, &mut pax)?;
                continue;
            }
            b'g' => {
                let data = read_meta(&mut r, size)?;
                let mut global = Pax::default();
                parse_pax(&data, &mut global)?;
                if global.path.is_some() || global.linkpath.is_some() {
                    return Err("the tarball has a global pax path".into());
                }
                continue;
            }
            b'L' => {
                long_name = Some(text(&read_meta(&mut r, size)?));
                continue;
            }
            b'K' => {
                long_link = Some(text(&read_meta(&mut r, size)?));
                continue;
            }
            _ => {}
        }
        // A real entry: its name, link target and size, with what the
        // headers before it said taking precedence.
        let mut name = text(&block[0..100]);
        let prefix = text(&block[345..500]);
        let ustar = &block[257..262] == b"ustar";
        if ustar && !prefix.is_empty() {
            name = [prefix.as_slice(), b"/", name.as_slice()].concat();
        }
        if let Some(n) = long_name.take() {
            name = n;
        }
        if let Some(n) = pax.path.take() {
            name = n;
        }
        let mut link = text(&block[157..257]);
        if let Some(l) = long_link.take() {
            link = l;
        }
        if let Some(l) = pax.linkpath.take() {
            link = l;
        }
        if let Some(s) = pax.size.take() {
            size = s;
        }
        entries += 1;
        if entries > limits.max_entries {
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
        // Not through a link the archive made.
        for end in 1..parts.len() {
            let prefix: Vec<Vec<u8>> = parts[..end].iter().map(|c| c.to_vec()).collect();
            if links.contains(&prefix) {
                return Err(format!(
                    "the tarball writes {:?} through a symbolic link it made",
                    String::from_utf8_lossy(&name)
                ));
            }
        }
        match kind {
            b'0' | 0 | b'7' => {
                if size > limits.max_file_bytes {
                    return Err(format!(
                        "the tarball has a file over {} bytes: {}",
                        limits.max_file_bytes,
                        String::from_utf8_lossy(&name)
                    ));
                }
                if r.read + size.div_ceil(512) * 512 > r.cap {
                    return Err(format!("the tarball expands to more than {} bytes", r.cap));
                }
                r.skip(size.div_ceil(512) * 512)?;
            }
            b'5' => {}
            b'2' => {
                let raw = String::from_utf8_lossy(&link).into_owned();
                if link.is_empty() || link.len() > MAX_PATH_BYTES || link.contains(&0) {
                    return Err(format!(
                        "the tarball has a symbolic link with a bad target: {}",
                        String::from_utf8_lossy(&name)
                    ));
                }
                if link[0] == b'/' {
                    return Err(format!(
                        "the tarball has a symbolic link to an absolute path: {} -> {raw}",
                        String::from_utf8_lossy(&name)
                    ));
                }
                // Resolved from the folder the link sits in, at every step: it
                // must stay inside the top folder.
                let mut at: Vec<&[u8]> = parts[..parts.len() - 1].to_vec();
                for c in link.split(|b| *b == b'/') {
                    match c {
                        b"" | b"." => {}
                        b".." => {
                            at.pop();
                        }
                        c => at.push(c),
                    }
                    if at.first().is_none_or(|t| *t != top) {
                        return Err(format!(
                            "the tarball has a symbolic link that leaves its folder: {} -> {raw}",
                            String::from_utf8_lossy(&name)
                        ));
                    }
                }
                links.insert(parts.iter().map(|c| c.to_vec()).collect());
            }
            b'1' => {
                let target = components(&link, "hard link target")?;
                if target.first().is_none_or(|t| *t != top) {
                    return Err(format!(
                        "the tarball has a hard link to a path outside its folder: {} -> {}",
                        String::from_utf8_lossy(&name),
                        String::from_utf8_lossy(&link)
                    ));
                }
            }
            b'3' | b'4' | b'6' => {
                return Err(format!(
                    "the tarball has a device or fifo: {}",
                    String::from_utf8_lossy(&name)
                ))
            }
            other => {
                return Err(format!(
                    "the tarball has an entry of a type this does not accept ({:?}): {}",
                    other as char,
                    String::from_utf8_lossy(&name)
                ))
            }
        }
    }
    Ok(Summary {
        entries,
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
