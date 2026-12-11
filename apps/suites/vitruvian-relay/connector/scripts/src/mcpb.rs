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

//! The Claude Desktop extension, `vitruvian-desktop-relay-mcp-<version>.mcpb`: a zip that holds
//! `plugin/claude-desktop/` (a `manifest.json` and `server/launch.sh`) and
//! nothing else. It is a second way to give Claude Desktop the vrelay tools
//! (the first is `vrelay agents install`, which edits Desktop's config and
//! keeps itself current); people who would rather click an extension get this.
//!
//! The manifest follows the MCPB spec (anthropics/mcpb, MANIFEST.md, 0.3):
//! `manifest_version`, `name`, `version`, `description`, `author`, and a
//! `server` of type `binary` with an `entry_point` and an `mcp_config`.
//!
//! **Why it needs no place in the payload hash.** `install --from` and
//! `vrelay update` never read it: it is a separate asset, installed by a
//! person double-clicking it, and what it runs is the vrelay that is already
//! installed (`launch.sh` starts `~/.local/share/vrelay/vrelay mcp`), which
//! was verified when it was installed. It holds no binary of its own (so
//! nothing to sign or notarise, and no copy of vrelay to fall behind the one
//! that runs). And it is built from `plugin/claude-desktop/` *inside the
//! release folder, after it is sealed*: the very files the signed `install`
//! pins, so the extension cannot differ from the pinned plugin folder. The
//! one script in it is held equal to the command every other manifest runs
//! by a test. It is not itself signed (`mcpb sign`), so Claude Desktop
//! shows it as unsigned; the release's GitHub checks are its provenance.
//!
//! The zip is written here (stored, not compressed: it is a few kilobytes)
//! rather than by `zip`, so the bytes depend only on the inputs: fixed
//! timestamps, sorted names, normalised modes.

use std::path::{Path, PathBuf};

use serde_json::Value;
use vitruvian_relay_connector::version::Version;
use vitruvian_relay_connector::Result;

/// The extension's file name for a release: the plugin's own name (the
/// repository's `vitruvian-<product>-mcp`), then the version.
pub fn mcpb_name(v: &Version) -> String {
    format!("{}-{v}.mcpb", vitruvian_relay_connector::agents::NAME)
}

/// Where the extension's files are, inside a release folder.
pub const FOLDER: &str = "plugin/claude-desktop";

/// One file in the zip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// A relative path with `/` separators.
    pub path: String,
    /// 0o755 or 0o644.
    pub mode: u32,
    pub data: Vec<u8>,
}

/// Every file under `dir`, sorted by path. A link is an error: the zip
/// holds files.
pub fn read_folder(dir: &Path) -> Result<Vec<Entry>> {
    use std::os::unix::fs::PermissionsExt;
    fn walk(base: &Path, dir: &Path, out: &mut Vec<Entry>) -> Result<()> {
        let rd = std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
        for e in rd {
            let e = e.map_err(|e| format!("read {}: {e}", dir.display()))?;
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name == ".DS_Store" || name.starts_with("._") {
                continue;
            }
            let meta =
                std::fs::symlink_metadata(&p).map_err(|e| format!("read {}: {e}", p.display()))?;
            if meta.is_dir() {
                walk(base, &p, out)?;
            } else if meta.is_file() {
                let rel = p
                    .strip_prefix(base)
                    .map_err(|e| e.to_string())?
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push(Entry {
                    path: rel,
                    mode: if meta.permissions().mode() & 0o111 != 0 {
                        0o755
                    } else {
                        0o644
                    },
                    data: std::fs::read(&p).map_err(|e| format!("read {}: {e}", p.display()))?,
                });
            } else {
                return Err(format!(
                    "{} is a link or special file: an extension holds plain files",
                    p.display()
                ));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// Checks the manifest against what the MCPB spec requires of a binary
/// extension, and that it is this release's.
pub fn check_manifest(entries: &[Entry], version: &Version) -> Result<()> {
    let m = entries
        .iter()
        .find(|e| e.path == "manifest.json")
        .ok_or("the extension has no manifest.json")?;
    let v: Value = serde_json::from_slice(&m.data)
        .map_err(|e| format!("the extension's manifest.json does not parse: {e}"))?;
    let text = |p: &[&str]| -> Option<&str> {
        p.iter()
            .try_fold(&v, |v, k| v.get(*k))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    match text(&["manifest_version"]) {
        Some("0.2" | "0.3") => {}
        other => {
            return Err(format!(
                "the extension's manifest_version is {other:?}; this builds 0.2 or 0.3 manifests"
            ))
        }
    }
    for (what, path) in [
        ("name", &["name"][..]),
        ("description", &["description"]),
        ("author.name", &["author", "name"]),
        (
            "server.mcp_config.command",
            &["server", "mcp_config", "command"],
        ),
    ] {
        if text(path).is_none() {
            return Err(format!("the extension's manifest.json has no {what}"));
        }
    }
    let have = text(&["version"]).unwrap_or("");
    if have != version.to_string() {
        return Err(format!(
            "the extension's manifest.json is version {have:?}, not {version}: release-please \
             did not move it with the connector"
        ));
    }
    if text(&["server", "type"]) != Some("binary") {
        return Err("the extension's server.type must be \"binary\"".into());
    }
    let entry = text(&["server", "entry_point"]).ok_or("the manifest has no server.entry_point")?;
    if !entries.iter().any(|e| e.path == entry) {
        return Err(format!("the extension's entry_point {entry} is not in it"));
    }
    Ok(())
}

/// The CRC-32 zip uses (IEEE, reflected).
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    !data.iter().fold(!0u32, |c, b| {
        table[((c ^ *b as u32) & 0xff) as usize] ^ (c >> 8)
    })
}

/// 1980-01-01 00:00:00, in the zip's two 16-bit fields.
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = (1 << 5) | 1;

/// A zip of `entries`, stored, in the order given.
pub fn zip(entries: &[Entry]) -> Result<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    let u16le = |v: &mut Vec<u8>, x: u16| v.extend(x.to_le_bytes());
    let u32le = |v: &mut Vec<u8>, x: u32| v.extend(x.to_le_bytes());
    for e in entries {
        let size = u32::try_from(e.data.len()).map_err(|_| "a file is over 4 GiB")?;
        let offset = u32::try_from(out.len()).map_err(|_| "the zip is over 4 GiB")?;
        let name = e.path.as_bytes();
        let crc = crc32(&e.data);
        // Local header.
        u32le(&mut out, 0x0403_4b50);
        u16le(&mut out, 20); // needed to extract
        u16le(&mut out, 0x0800); // names are UTF-8
        u16le(&mut out, 0); // stored
        u16le(&mut out, DOS_TIME);
        u16le(&mut out, DOS_DATE);
        u32le(&mut out, crc);
        u32le(&mut out, size);
        u32le(&mut out, size);
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, 0);
        out.extend(name);
        out.extend(&e.data);
        // Central directory entry.
        u32le(&mut central, 0x0201_4b50);
        u16le(&mut central, (3 << 8) | 20); // made on Unix, so the mode below means something
        u16le(&mut central, 20);
        u16le(&mut central, 0x0800);
        u16le(&mut central, 0);
        u16le(&mut central, DOS_TIME);
        u16le(&mut central, DOS_DATE);
        u32le(&mut central, crc);
        u32le(&mut central, size);
        u32le(&mut central, size);
        u16le(&mut central, name.len() as u16);
        u16le(&mut central, 0); // extra
        u16le(&mut central, 0); // comment
        u16le(&mut central, 0); // disk
        u16le(&mut central, 0); // internal attributes
        u32le(&mut central, (0o100000 | e.mode) << 16); // a regular file with this mode
        u32le(&mut central, offset);
        central.extend(name);
    }
    let cd_offset = u32::try_from(out.len()).map_err(|_| "the zip is over 4 GiB")?;
    let count = u16::try_from(entries.len()).map_err(|_| "too many files")?;
    let cd_size = central.len() as u32;
    out.extend(central);
    u32le(&mut out, 0x0605_4b50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, count);
    u16le(&mut out, count);
    u32le(&mut out, cd_size);
    u32le(&mut out, cd_offset);
    u16le(&mut out, 0);
    Ok(out)
}

fn le16(b: &[u8], at: usize) -> Result<u16> {
    b.get(at..at + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| "the zip is cut short".to_string())
}

fn le32(b: &[u8], at: usize) -> Result<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| "the zip is cut short".to_string())
}

/// Reads a zip [`zip`] wrote (stored files only), checking every CRC. Refuses
/// absolute paths, `..`, and a name twice.
pub fn unzip(bytes: &[u8]) -> Result<Vec<Entry>> {
    read_zip(bytes, false)
}

/// [`unzip`] for a zip of an app bundle (what `macos_application` writes):
/// folder entries (`Name.app/`, a name ending in `/`) are allowed and left
/// out, since a file's folders are made when it is written, and a link is
/// refused. Stored files only, as [`unzip`]. Everything else is as strict.
pub fn unzip_tree(bytes: &[u8]) -> Result<Vec<Entry>> {
    read_zip(bytes, true)
}

fn read_zip(bytes: &[u8], tree: bool) -> Result<Vec<Entry>> {
    let end = bytes
        .windows(4)
        .rposition(|w| w == [0x50, 0x4b, 0x05, 0x06])
        .ok_or("not a zip: no end-of-directory record")?;
    // A zip64 archive says so with a locator just before the end record, and
    // with counts or an offset that are all ones there. Nothing here reads one.
    let zip64_locator = end >= 20 && bytes[end - 20..end - 16] == [0x50, 0x4b, 0x06, 0x07];
    if zip64_locator || le16(bytes, end + 10)? == 0xffff || le32(bytes, end + 16)? == 0xffff_ffff {
        return Err("it is a zip64 archive, which this reader does not support".into());
    }
    let count = le16(bytes, end + 10)? as usize;
    let mut at = le32(bytes, end + 16)? as usize;
    let mut out: Vec<Entry> = Vec::new();
    for _ in 0..count {
        if le32(bytes, at)? != 0x0201_4b50 {
            return Err("not a zip: bad directory entry".into());
        }
        let method = le16(bytes, at + 10)?;
        let crc = le32(bytes, at + 16)?;
        let size = le32(bytes, at + 20)? as usize;
        let name_len = le16(bytes, at + 28)? as usize;
        let extra_len = le16(bytes, at + 30)? as usize;
        let comment_len = le16(bytes, at + 32)? as usize;
        let attrs = le32(bytes, at + 38)?;
        let local = le32(bytes, at + 42)? as usize;
        let name = std::str::from_utf8(
            bytes
                .get(at + 46..at + 46 + name_len)
                .ok_or("the zip is cut short")?,
        )
        .map_err(|_| "a name in the zip is not UTF-8")?
        .to_string();
        if method != 0 {
            return Err(format!("{name} is compressed: this reads stored zips only"));
        }
        // A folder entry of a bundle's zip: nothing to read.
        let folder = tree && name.ends_with('/');
        let plain = if folder {
            &name[..name.len() - 1]
        } else {
            &name
        };
        if plain.starts_with('/') || plain.split('/').any(|p| p == ".." || p.is_empty()) {
            return Err(format!("{name} is not a plain relative path"));
        }
        if folder {
            at += 46 + name_len + extra_len + comment_len;
            continue;
        }
        if tree && (attrs >> 16) & 0o170000 == 0o120000 {
            return Err(format!("{name} is a link: a bundle's zip holds files"));
        }
        if out.iter().any(|e| e.path == name) {
            return Err(format!("{name} is in the zip twice"));
        }
        if le32(bytes, local)? != 0x0403_4b50 {
            return Err("not a zip: bad file header".into());
        }
        let data_at =
            local + 30 + le16(bytes, local + 26)? as usize + le16(bytes, local + 28)? as usize;
        let data = bytes
            .get(data_at..data_at + size)
            .ok_or("the zip is cut short")?
            .to_vec();
        if crc32(&data) != crc {
            return Err(format!("{name} does not match its CRC"));
        }
        out.push(Entry {
            path: name,
            mode: (attrs >> 16) & 0o777,
            data,
        });
        at += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

/// Reads and checks a `.mcpb` file: a zip with a manifest for this release.
pub fn check_file(path: &Path, version: &Version) -> Result<Vec<Entry>> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let entries = unzip(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    check_manifest(&entries, version).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(entries)
}

/// Writes `out/vitruvian-desktop-relay-mcp-<version>.mcpb` from `folder/plugin/claude-desktop/`
/// (the release folder, so the files are the sealed ones). `None` when the
/// release has no plugin folder at all; an error when it has one without the
/// extension.
pub fn write(folder: &Path, version: &Version, out: &Path) -> Result<Option<PathBuf>> {
    if !folder.join("plugin").is_dir() {
        return Ok(None);
    }
    let src = folder.join(FOLDER);
    if !src.is_dir() {
        return Err(format!(
            "the plugin folder has no claude-desktop/ (the Claude Desktop extension): {}",
            src.display()
        ));
    }
    let entries = read_folder(&src)?;
    check_manifest(&entries, version)?;
    std::fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let path = out.join(mcpb_name(version));
    std::fs::write(&path, zip(&entries)?).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(Some(path))
}
