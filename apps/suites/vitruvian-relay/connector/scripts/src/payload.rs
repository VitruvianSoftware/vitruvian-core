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

//! The release's unsigned payload, pinned by the signed installer.
//!
//! A release tarball holds two signed binaries (`vrelay`, `install`), the
//! signed app vrelay runs from (`Vitruvian Desktop Relay.app`), and things no
//! signature covers: `node_modules/` (the code that actually runs
//! remote calls), `plugin/` (once it exists) and the two plist templates. The
//! release's `.sha256` does not protect them: whoever can replace the release's
//! files can replace the tarball and its checksum together. So:
//!
//! - **`package` seals the release** ([`seal`]): it hashes the assembled
//!   `node_modules/` and `plugin/` ([`tree_hash`]: every path, the contents,
//!   whether each file is executable, and relative links as links), takes the
//!   SHA-256 of the signed `vrelay` and the tree hash of the signed app, and
//!   writes the four into the [`SLOT`] inside the `install` binary, *before*
//!   `install` is signed (so `vrelay` and the app are signed first). The
//!   Developer ID signature then covers them. Binding `install` to the one
//!   `vrelay` and the one app closes a pairing attack: another validly signed
//!   `vrelay` or app (an older, vulnerable one) next to a genuine `install`
//!   and its own `node_modules` would pass every other check.
//! - **`install --from` checks** ([`verify`]): it recomputes the hashes of the
//!   folder it was given and refuses on any difference, before it copies
//!   anything. `vrelay update` runs the staged `install --from`, so an update
//!   is checked the same way. An `install` whose slot was never filled (a
//!   Bazel build) refuses `--from` altogether.
//! - **The plists are not read from the folder**: they are compiled into
//!   `install` ([`EMBEDDED_PLIST`], [`EMBEDDED_UPDATE_PLIST`]), and the loose
//!   copies in the tarball must be identical or `--from` refuses.
//!
//! The Bazel-runfiles install (`bazel run ...:install`) does not use any of
//! this: it installs a tree that was just built from the checkout.
//!
//! What the hash does not cover: modification times, owners, any mode bit
//! but "executable", and extended attributes.

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use vitruvian_relay_connector::update::Sha256;
use vitruvian_relay_connector::Result;

use crate::layout::lexical_join;

/// The plist templates the installer uses for a release, compiled in.
pub const EMBEDDED_PLIST: &str = include_str!("../com.vitruvian.vrelay.plist");
pub const EMBEDDED_UPDATE_PLIST: &str = include_str!("../com.vitruvian.vrelay.update.plist");

/// What an unfilled hash field holds.
const UNSET: u8 = b'-';
/// A filled plugin field when the release has no `plugin/` folder.
const NO_PLUGIN: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const FIELD: usize = 64;
/// The words that start the slot; split in two so the full text exists only
/// in [`SLOT`] (and `patch_slot` can tell it found exactly one).
const MAGIC_A: &[u8] = b"VRELAY-PAYLOAD-";
const MAGIC_B: &[u8] = b"SLOT:v3:";
const MAGIC_LEN: usize = MAGIC_A.len() + MAGIC_B.len();
const FIELDS: usize = 4;
const SLOT_LEN: usize = MAGIC_LEN + FIELDS * FIELD;

/// The slot `package` fills in: the magic, then the hash of `node_modules/`,
/// the hash of `plugin/`, the SHA-256 of the signed `vrelay` that ships with
/// this installer and the tree hash of the signed `Vitruvian Desktop Relay.app`, 64
/// hex characters each. Unfilled, the fields are dashes. `#[used]` keeps it
/// in the binary; [`baked`] reads it at run time, so it cannot be folded into
/// a constant. (v2, before the app, had three fields; v3 reads v3 only.)
#[used]
static SLOT: [u8; SLOT_LEN] = *b"VRELAY-PAYLOAD-SLOT:v3:----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------";

fn magic() -> Vec<u8> {
    [MAGIC_A, MAGIC_B].concat()
}

/// The slot as compiled: what `package` finds in an unpatched `install`.
pub fn unfilled_slot() -> Vec<u8> {
    std::hint::black_box(&SLOT).to_vec()
}

/// The hashes a release must have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expected {
    pub node_modules: String,
    /// `None`: the release has no `plugin/` folder.
    pub plugin: Option<String>,
    /// The SHA-256 of the release's `vrelay` file (as signed). It ties this
    /// installer to that one `vrelay`: pairing it with another validly signed
    /// build, an older one say, is refused.
    pub vrelay: String,
    /// The [`tree_hash`] of the release's `Vitruvian Desktop Relay.app` (as signed),
    /// which ties this installer to that one app the same way.
    pub app: String,
}

fn is_hash(s: &[u8]) -> bool {
    s.len() == FIELD && s.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The slot's contents: `None` when it was never filled, an error when it is
/// neither that nor valid.
pub fn parse_slot(slot: &[u8]) -> Result<Option<Expected>> {
    let m = magic();
    if slot.len() != SLOT_LEN || !slot.starts_with(&m) {
        return Err("the installer's payload slot is damaged".into());
    }
    let fields: Vec<&[u8]> = slot[m.len()..].chunks(FIELD).collect();
    let [node, plugin, vrelay, app] = fields[..] else {
        return Err("the installer's payload slot is damaged".into());
    };
    if fields.iter().all(|f| f.iter().all(|b| *b == UNSET)) {
        return Ok(None);
    }
    if !fields.iter().all(|f| is_hash(f)) {
        return Err("the installer's payload slot is damaged".into());
    }
    let text = |f: &[u8]| std::str::from_utf8(f).expect("hex is ASCII").to_string();
    let plugin = text(plugin);
    Ok(Some(Expected {
        node_modules: text(node),
        plugin: (plugin != NO_PLUGIN).then_some(plugin),
        vrelay: text(vrelay),
        app: text(app),
    }))
}

/// What this running `install` was sealed with: `None` for a build nobody
/// sealed (Bazel's), an error if its slot is damaged.
pub fn baked() -> Result<Option<Expected>> {
    parse_slot(std::hint::black_box(&SLOT))
}

/// Fills the slot in the bytes of an `install` binary. Exactly one unfilled
/// slot must be there.
pub fn patch_slot(binary: &mut [u8], e: &Expected) -> Result<()> {
    let m = magic();
    let at: Vec<usize> = binary
        .windows(m.len())
        .enumerate()
        .filter(|(_, w)| *w == m.as_slice())
        .map(|(i, _)| i)
        .collect();
    let [start] = at[..] else {
        return Err(format!(
            "expected one payload slot in the installer, found {}",
            at.len()
        ));
    };
    let end = start + SLOT_LEN;
    if end > binary.len() {
        return Err("the installer's payload slot is cut short".into());
    }
    if parse_slot(&binary[start..end])?.is_some() {
        return Err("the installer's payload slot is already filled".into());
    }
    let plugin = e.plugin.as_deref().unwrap_or(NO_PLUGIN);
    let hashes = [
        e.node_modules.as_str(),
        plugin,
        e.vrelay.as_str(),
        e.app.as_str(),
    ];
    for h in hashes {
        if !is_hash(h.as_bytes()) {
            return Err(format!("{h:?} is not a payload hash"));
        }
    }
    let fields = &mut binary[start + m.len()..end];
    for (field, h) in fields.chunks_mut(FIELD).zip(hashes) {
        field.copy_from_slice(h.as_bytes());
    }
    Ok(())
}

/// A hash of a whole folder: for every entry under `root`, in name order, its
/// path, and then
/// - a folder: that it is one;
/// - a file: whether it is executable, its length and every byte;
/// - a symlink: its target, which must be relative and stay inside `root`
///   (the same rule `layout::copy_tree` keeps).
///
/// Anything else (a socket, a device) is an error, and so is a link that
/// leaves the folder. The folder itself must not be a link.
pub fn tree_hash(root: &Path) -> Result<String> {
    let meta =
        std::fs::symlink_metadata(root).map_err(|e| format!("read {}: {e}", root.display()))?;
    if !meta.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    let mut h = Sha256::new();
    h.update(b"vrelay-payload-tree-v1\n");
    hash_dir(root, root, &mut h)?;
    Ok(h.finish_hex())
}

fn hash_dir(root: &Path, dir: &Path, h: &mut Sha256) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .map(|e| e.map(|e| e.file_name()))
        .collect::<std::io::Result<_>>()
        .map_err(|e| format!("read {}: {e}", dir.display()))?;
    names.sort();
    for name in names {
        let path = dir.join(&name);
        let rel = path.strip_prefix(root).expect("under the root");
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| format!("read {}: {e}", path.display()))?;
        let kind = meta.file_type();
        let record = |tag: &[u8], h: &mut Sha256| {
            h.update(tag);
            h.update(b"\0");
            h.update(rel.as_os_str().as_bytes());
            h.update(b"\0");
        };
        if kind.is_symlink() {
            let target =
                std::fs::read_link(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            let inside = !target.is_absolute()
                && lexical_join(path.parent().unwrap_or(root), &target)
                    .is_some_and(|p| p.starts_with(root));
            if !inside {
                return Err(format!(
                    "{} is a link to {}, outside the folder",
                    path.display(),
                    target.display()
                ));
            }
            record(b"L", h);
            h.update(target.as_os_str().as_bytes());
            h.update(b"\0");
        } else if kind.is_dir() {
            record(b"D", h);
            hash_dir(root, &path, h)?;
        } else if kind.is_file() {
            record(b"F", h);
            let exec = meta.permissions().mode() & 0o111 != 0;
            h.update(if exec { b"x" } else { b"n" });
            h.update(b"\0");
            h.update(meta.len().to_string().as_bytes());
            h.update(b"\0");
            h.update_file(&path)?;
        } else {
            return Err(format!("{} is not a file, folder or link", path.display()));
        }
    }
    Ok(())
}

/// The SHA-256 of the release's `vrelay`, which must be a plain file.
fn vrelay_hash(release: &Path) -> Result<String> {
    let vrelay = release.join("vrelay");
    let meta = std::fs::symlink_metadata(&vrelay)
        .map_err(|e| format!("read {}: {e}", vrelay.display()))?;
    if !meta.file_type().is_file() {
        return Err(format!("{} is not a plain file", vrelay.display()));
    }
    vitruvian_relay_connector::update::sha256_file(&vrelay)
}

/// The hashes of a release folder (`vrelay-<v>/`).
pub fn compute(release: &Path) -> Result<Expected> {
    let plugin = release.join("plugin");
    Ok(Expected {
        vrelay: vrelay_hash(release)?,
        app: tree_hash(&release.join(crate::bundle::APP_NAME))?,
        node_modules: tree_hash(&release.join("node_modules"))?,
        plugin: match std::fs::symlink_metadata(&plugin) {
            Ok(_) => Some(tree_hash(&plugin)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("read {}: {e}", plugin.display())),
        },
    })
}

/// Fails unless the release folder holds exactly what `expected` says.
pub fn verify(release: &Path, expected: &Expected) -> Result<()> {
    let got = compute(release)?;
    let refuse = |what: &str| {
        Err(format!(
            "{} does not match what this installer was built with ({what} changed, was added \
             or is missing), so it is not installed. Download the release again; if this \
             keeps happening, do not use it",
            release.display()
        ))
    };
    if got.node_modules != expected.node_modules {
        return refuse("node_modules");
    }
    if got.plugin != expected.plugin {
        return refuse("plugin");
    }
    if got.vrelay != expected.vrelay {
        return refuse("vrelay");
    }
    if got.app != expected.app {
        return refuse(crate::bundle::APP_NAME);
    }
    Ok(())
}

pub const NOT_SEALED: &str = "this installer was not sealed with a release's payload hashes (it \
     is a Bazel build, not the install in a release tarball), so it will not install a release \
     folder";

/// `install --verify-payload <dir>`, and the check `package` makes of its own
/// result: what this installer would say about the folder.
pub fn verify_with_baked(release: &Path) -> Result<()> {
    let expected = baked()?.ok_or(NOT_SEALED)?;
    verify(release, &expected)
}

/// Fills the installer in `release` with the hashes of that folder, and
/// checks the loose plists there are the ones compiled in. Returns the
/// hashes. The caller signs `install` afterwards.
pub fn seal(release: &Path) -> Result<Expected> {
    for (name, embedded) in [
        ("com.vitruvian.vrelay.plist", EMBEDDED_PLIST),
        ("com.vitruvian.vrelay.update.plist", EMBEDDED_UPDATE_PLIST),
    ] {
        let loose =
            std::fs::read_to_string(release.join(name)).map_err(|e| format!("read {name}: {e}"))?;
        if loose != embedded {
            return Err(format!(
                "{name} in the release is not the plist compiled into the installer"
            ));
        }
    }
    let expected = compute(release)?;
    let install: PathBuf = release.join("install");
    let mut bytes =
        std::fs::read(&install).map_err(|e| format!("read {}: {e}", install.display()))?;
    patch_slot(&mut bytes, &expected)?;
    // Written in place: same file, same mode.
    std::fs::write(&install, &bytes).map_err(|e| format!("write {}: {e}", install.display()))?;
    Ok(expected)
}
