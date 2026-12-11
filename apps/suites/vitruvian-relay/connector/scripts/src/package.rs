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

//! `bazel run //apps/suites/vitruvian-relay/connector/scripts:package -- --out <dir>`:
//! lays out the release tarball and its checksum.
//!
//! ```text
//! vrelay-<v>-darwin-arm64.tar.gz       one folder, vrelay-<v>/:
//!   vrelay                               the connector, a plain file (updaters
//!                                        up to 0.1.5 check and run this one)
//!   Vitruvian Desktop Relay.app/                 the app vrelay runs from (crate::bundle),
//!                                        with the setup window in Contents/Helpers/
//!                                        when `--setup-app` is given
//!   install                              the installer (`install --from .`)
//!   com.vitruvian.vrelay.plist           the agent's plist template
//!   com.vitruvian.vrelay.update.plist    the update agent's template
//!   node_modules/                        desktop-commander and what it imports
//!   plugin/                              only if connector/plugin/ exists
//! vrelay-<v>-darwin-arm64.tar.gz.sha256  `<sha256>  <tarball name>`
//! ```
//!
//! Before `install` is signed the release is sealed ([`crate::payload`]): the
//! hashes of `node_modules/`, `plugin/`, the signed `vrelay` and the signed
//! app go into `install`, so that `install --from` can refuse a release whose
//! files were swapped.
//!
//! With `--sign`, `vrelay`, the app and `install` are signed with the
//! Developer ID identity in the keychain (hardened runtime, secure
//! timestamp), as the installer signs a local build. Without it they are
//! signed ad hoc on a Mac (the app and `install`) or not at all, which is what
//! the tests use. The workflow signs, then notarizes; notarizing is not done
//! here because it needs the Apple credentials.
//!
//! The setup window (`Vitruvian Desktop Relay Setup.app`, built by Bazel from
//! `connector/setup`, a macOS-only target) is an optional input
//! (`--setup-app <its zip, or the unpacked .app>`): it is not a Bazel
//! dependency of this program, which also builds off a Mac. Without it the
//! package is what it was before. With it, it is signed before the app that
//! holds it (hardened runtime and no entitlements, under its own identifier;
//! ad hoc when the package is unsigned), so the app's seal, and the payload
//! hash, cover the signed helper.
//!
//! To add the agent plugins, put the folder at `connector/plugin/`: it goes
//! into the tarball as it is, with no change here (the BUILD file's
//! `plugin_files` filegroup picks up everything under it).

use std::path::{Path, PathBuf};
use std::process::Command;

use vitruvian_relay_connector::tarcheck::{inspect_file, LIMITS};
use vitruvian_relay_connector::update::{
    checksum_name, folder_name, sha256_file, sha256_hex, tarball_name,
};
use vitruvian_relay_connector::version::Version;
use vitruvian_relay_connector::Result;

use crate::{layout, Tools};

/// The inputs, relative to the runfiles folder (`install` and `plugin` are
/// beside the ones in the crate root).
pub const RUNFILES_INSTALL: &str = "_main/apps/suites/vitruvian-relay/connector/scripts/install";
pub const RUNFILES_PLUGIN: &str = "_main/apps/suites/vitruvian-relay/connector/plugin";
/// The identifier the release's `install` is signed with.
pub const INSTALL_IDENTIFIER: &str = "dev.vitruvian.vrelay-install";

/// What goes in the tarball.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageInputs {
    pub vrelay: PathBuf,
    pub install: PathBuf,
    pub plist: PathBuf,
    pub update_plist: PathBuf,
    pub node_modules: PathBuf,
    /// `connector/plugin/`, when it exists.
    pub plugin: Option<PathBuf>,
    /// The setup window: the zip of the `macos_application`, or an unpacked
    /// `.app`. Not in the runfiles; the caller names it (`--setup-app`).
    pub setup_app: Option<PathBuf>,
}

impl PackageInputs {
    pub fn from_runfiles(dirs: &[PathBuf]) -> Result<PackageInputs> {
        dirs.iter()
            .find_map(|d| {
                let i = PackageInputs {
                    vrelay: d.join(crate::RUNFILES_VRELAY),
                    install: d.join(RUNFILES_INSTALL),
                    plist: d.join(crate::RUNFILES_PLIST),
                    update_plist: d.join(crate::RUNFILES_UPDATE_PLIST),
                    node_modules: d.join(crate::RUNFILES_NODE_MODULES),
                    plugin: Some(d.join(RUNFILES_PLUGIN)).filter(|p| p.is_dir()),
                    setup_app: None,
                };
                (i.vrelay.is_file()
                    && i.install.is_file()
                    && i.plist.is_file()
                    && i.update_plist.is_file()
                    && i.node_modules.join(layout::DC_PACKAGE).is_dir())
                .then_some(i)
            })
            .ok_or_else(|| {
                let looked: Vec<_> = dirs.iter().map(|d| d.display().to_string()).collect();
                format!(
                    "cannot find vrelay, install, the plists and desktop-commander in the \
                     runfiles (looked in {}). Run it with: \
                     bazel run //apps/suites/vitruvian-relay/connector/scripts:package -- --out <dir>",
                    looked.join(", ")
                )
            })
    }
}

/// Lays the release folder out inside `stage` and returns it
/// (`stage/vrelay-<version>`). `stage` is made if it is not there; the
/// folder must not be.
pub fn assemble(i: &PackageInputs, version: &Version, stage: &Path) -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let folder = stage.join(folder_name(version));
    if std::fs::symlink_metadata(&folder).is_ok() {
        return Err(format!("{} already exists", folder.display()));
    }
    std::fs::create_dir_all(&folder).map_err(|e| format!("create {}: {e}", folder.display()))?;
    let put = |from: &Path, name: &str, mode: u32| -> Result<()> {
        let to = folder.join(name);
        std::fs::copy(from, &to).map_err(|e| format!("copy {}: {e}", from.display()))?;
        std::fs::set_permissions(&to, std::fs::Permissions::from_mode(mode))
            .map_err(|e| format!("chmod {}: {e}", to.display()))
    };
    put(&i.vrelay, "vrelay", 0o755)?;
    // The app, around its own copy of the same vrelay: both are signed
    // separately, and the bare one stays for updaters up to 0.1.5.
    let app = crate::bundle::assemble_app(&folder, &i.vrelay, &version.to_string())?;
    if let Some(setup) = &i.setup_app {
        crate::bundle::place_setup_app(&app, setup)?;
    }
    put(&i.install, "install", 0o755)?;
    put(&i.plist, "com.vitruvian.vrelay.plist", 0o644)?;
    put(&i.update_plist, "com.vitruvian.vrelay.update.plist", 0o644)?;
    // Bazel's runfiles hold absolute links into its output tree: copying
    // follows them, so the tarball stands alone.
    let nm = folder.join("node_modules");
    layout::copy_tree(&i.node_modules, &nm)?;
    // A ustar link holds a target of at most 100 bytes, and pnpm's store
    // names make a few longer: shorten those store folders' names.
    shorten_store_links(&nm)?;
    // The search the install checks for on this Mac must be in the package.
    let platform = layout::rg_platform()
        .ok_or("@vscode/ripgrep has no rg for this platform, so search would not work")?;
    layout::find_rg(&nm, &platform)
        .map_err(|e| format!("the package would not be able to search: {e}"))?;
    if let Some(plugin) = &i.plugin {
        layout::copy_tree(plugin, &folder.join("plugin"))?;
    }
    Ok(folder)
}

/// The longest symlink target a ustar header holds.
pub const USTAR_LINK_MAX: usize = 100;

/// The store folder to shorten next, or `None` when every link fits. Only the
/// links and the folder names decide, never the order they are listed in (that
/// is the file system's, and the renamed set is part of the package's hash):
/// the first over-long link by path, and the longest store folder it names
/// (the smallest name among equals).
pub(crate) fn next_store_rename(
    links: &[(PathBuf, PathBuf)],
    stores: &std::collections::HashSet<String>,
) -> Result<Option<String>> {
    let mut sorted: Vec<&(PathBuf, PathBuf)> = links.iter().collect();
    sorted.sort();
    let Some((link, target)) = sorted
        .into_iter()
        .find(|(_, t)| t.as_os_str().len() > USTAR_LINK_MAX)
    else {
        return Ok(None);
    };
    let t = target.to_string_lossy();
    t.split('/')
        .filter(|c| stores.contains(*c))
        .max_by(|a, b| a.len().cmp(&b.len()).then_with(|| b.cmp(a)))
        .map(|c| Some(c.to_string()))
        .ok_or_else(|| {
            format!(
                "{} is a link whose target ({} bytes) is over what a ustar header holds \
                 ({USTAR_LINK_MAX}) and names no store folder that could be shortened: {t}",
                link.display(),
                t.len()
            )
        })
}

/// pnpm's virtual store (`.aspect_rules_js/<name>@<version>/node_modules/...`)
/// links packages to each other with relative targets that include a store
/// folder's whole name, so a few exceed what a ustar header holds
/// ([`USTAR_LINK_MAX`]). Ustar is what the release is written in, so rather
/// than another format, the store folder in such a target gets a short name
/// (`s-` and 12 hex digits of the SHA-256 of the old one: deterministic, so the
/// package and its hashes are the same every build), and every link that names
/// it is rewritten. Each store folder moves as a whole inside the same parent,
/// so every link between packages still resolves, to the same package, and
/// Node finds each package's dependencies where it did. Only the folders a long
/// link needs are renamed. A link that is still too long afterwards (no store
/// folder in it to shorten) is an error. Returns how many were renamed.
pub fn shorten_store_links(nm: &Path) -> Result<usize> {
    fn links(dir: &Path, out: &mut Vec<(PathBuf, PathBuf)>) -> Result<()> {
        for e in std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
            let path = e
                .map_err(|e| format!("read {}: {e}", dir.display()))?
                .path();
            let meta = std::fs::symlink_metadata(&path)
                .map_err(|e| format!("read {}: {e}", path.display()))?;
            if meta.file_type().is_symlink() {
                let t = std::fs::read_link(&path)
                    .map_err(|e| format!("read {}: {e}", path.display()))?;
                out.push((path, t));
            } else if meta.is_dir() {
                links(&path, out)?;
            }
        }
        Ok(())
    }
    let store = nm.join(".aspect_rules_js");
    let mut renamed = 0;
    for _ in 0..=1024 {
        let mut all = Vec::new();
        links(nm, &mut all)?;
        let stores: std::collections::HashSet<String> = std::fs::read_dir(&store)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let Some(old) = next_store_rename(&all, &stores)? else {
            return Ok(renamed);
        };
        let alias = format!("s-{}", &sha256_hex(old.as_bytes())[..12]);
        let to = store.join(&alias);
        if std::fs::symlink_metadata(&to).is_ok() {
            return Err(format!("the store folder name {alias} is already taken"));
        }
        let from = store.join(&old);
        std::fs::rename(&from, &to).map_err(|e| format!("rename {} to {alias}: {e}", old))?;
        // Every link that names the folder, wherever it is. A link inside the
        // folder just renamed is at its new place now.
        for (path, target) in &all {
            let text = target.to_string_lossy();
            if !text.split('/').any(|c| c == old) {
                continue;
            }
            let path = match path.strip_prefix(&from) {
                Ok(inside) => to.join(inside),
                Err(_) => path.clone(),
            };
            let new: Vec<&str> = text
                .split('/')
                .map(|c| if c == old { alias.as_str() } else { c })
                .collect();
            std::fs::remove_file(&path).map_err(|e| format!("replace {}: {e}", path.display()))?;
            std::os::unix::fs::symlink(new.join("/"), &path)
                .map_err(|e| format!("link {}: {e}", path.display()))?;
        }
        renamed += 1;
    }
    Err("too many store folders needed shortening".into())
}

/// Gives `install`, or the app, an ad hoc signature (`codesign --force --sign
/// -`). Filling `install`'s payload slot ([`crate::payload::seal`]) breaks the
/// one the linker put on it, and an arm64 Mac kills a binary whose signature
/// is broken; the app, freshly assembled, has none that covers the bundle.
/// For an unsigned package (tests and checks) and the app of an
/// `install --unsigned` only; a release is signed properly.
pub fn resign_ad_hoc(tools: &Tools, binary: &Path) -> Result<()> {
    let out = Command::new(&tools.codesign)
        .args(["--force", "--sign", "-"])
        .arg(binary)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", tools.codesign.display()))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "codesign could not sign {} ad hoc: {}",
            binary.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Signs `vrelay` in `folder` with the keychain's Developer ID identity, the
/// way the installer signs a local build. Returns who signed. This comes
/// before [`crate::payload::seal`], which pins the signed file's hash.
pub fn sign_vrelay(tools: &Tools, folder: &Path, backoff: std::time::Duration) -> Result<String> {
    let id = crate::find_identity(tools)?;
    crate::sign(
        tools,
        &id,
        &folder.join("vrelay"),
        crate::IDENTIFIER,
        crate::Entitlements::Vrelay,
        backoff,
    )?;
    Ok(id.name)
}

/// Signs `Vitruvian Desktop Relay.app` in `folder` with the keychain's Developer ID
/// identity: the bundle as a whole, its executable included, under the
/// identifier its Info.plist names ([`crate::bundle::BUNDLE_ID`]). Returns who
/// signed. Like [`sign_vrelay`] it comes before [`crate::payload::seal`],
/// which pins the signed app's tree hash, and after the bundle is complete.
pub fn sign_app(tools: &Tools, folder: &Path, backoff: std::time::Duration) -> Result<String> {
    let id = crate::find_identity(tools)?;
    crate::sign_path(
        tools,
        &id,
        &folder.join(crate::bundle::APP_NAME),
        None,
        crate::Entitlements::Vrelay,
        backoff,
    )?;
    Ok(id.name)
}

/// Signs the setup app nested in `Vitruvian Desktop Relay.app` in `folder`, if
/// there is one: hardened runtime and a timestamp like the rest, no
/// entitlements (it asks macOS for nothing itself), under its own identifier
/// ([`crate::bundle::SETUP_BUNDLE_ID`]). It comes before [`sign_app`]: the
/// app's signature seals the nested app as it is signed. Returns who signed,
/// or `None` when there is no setup app.
pub fn sign_setup_app(
    tools: &Tools,
    folder: &Path,
    backoff: std::time::Duration,
) -> Result<Option<String>> {
    let app = folder.join(crate::bundle::APP_NAME);
    if !crate::bundle::has_setup_app(&app) {
        return Ok(None);
    }
    let id = crate::find_identity(tools)?;
    crate::sign_path(
        tools,
        &id,
        &crate::bundle::setup_app_path(&app),
        Some(crate::bundle::SETUP_BUNDLE_ID),
        crate::Entitlements::None,
        backoff,
    )?;
    Ok(Some(id.name))
}

/// Signs `install` the same way. This comes after the seal, which writes into
/// the file, so the signature covers the hashes.
pub fn sign_install(tools: &Tools, folder: &Path, backoff: std::time::Duration) -> Result<String> {
    let id = crate::find_identity(tools)?;
    crate::sign(
        tools,
        &id,
        &folder.join("install"),
        INSTALL_IDENTIFIER,
        crate::Entitlements::None,
        backoff,
    )?;
    Ok(id.name)
}

/// What happens to the binaries and the app around the seal.
pub enum Signing<'a> {
    /// A release: sign `vrelay`, then the setup app (if the app holds one),
    /// then the app, seal, then sign `install`.
    DeveloperId {
        tools: &'a Tools,
        backoff: std::time::Duration,
    },
    /// An unsigned package on a Mac (tests, checks): the app is signed ad hoc
    /// before the seal, and sealing breaks the linker's signature on
    /// `install`, so it gets an ad hoc one after.
    AdHoc(&'a Tools),
    /// An unsigned package elsewhere: nothing.
    Leave,
}

/// What [`seal_and_sign`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    pub expected: crate::payload::Expected,
    /// Who signed (`DeveloperId` only).
    pub signer: Option<String>,
}

/// The one order that works: `vrelay` and then the app (the setup app inside
/// it, if there is one, before it) are signed first, because their hashes, as
/// signed, go into `install`'s payload slot with the hashes of what is
/// unsigned; `install` is signed after, because the seal writes into it and
/// the signature must cover what it wrote.
pub fn seal_and_sign(folder: &Path, signing: Signing<'_>) -> Result<Sealed> {
    let mut signer = None;
    match &signing {
        Signing::DeveloperId { tools, backoff } => {
            signer = Some(sign_vrelay(tools, folder, *backoff)?);
            sign_setup_app(tools, folder, *backoff)?;
            sign_app(tools, folder, *backoff)?;
        }
        Signing::AdHoc(tools) => {
            let app = folder.join(crate::bundle::APP_NAME);
            if crate::bundle::has_setup_app(&app) {
                resign_ad_hoc(tools, &crate::bundle::setup_app_path(&app))?;
            }
            resign_ad_hoc(tools, &app)?
        }
        Signing::Leave => {}
    }
    let expected = crate::payload::seal(folder)?;
    match &signing {
        Signing::DeveloperId { tools, backoff } => {
            sign_install(tools, folder, *backoff)?;
        }
        Signing::AdHoc(tools) => resign_ad_hoc(tools, &folder.join("install"))?,
        Signing::Leave => {}
    }
    Ok(Sealed { expected, signer })
}

/// A release is for Apple silicon: the binaries are, by their headers. These
/// are `vrelay`, the app's executable, `install`, and the setup app's
/// executable when the app holds one.
pub fn check_arm64(folder: &Path) -> Result<()> {
    let app = folder.join(crate::bundle::APP_NAME);
    let mut binaries = vec![
        ("vrelay".to_string(), folder.join("vrelay")),
        (
            format!("{}/Contents/MacOS/vrelay", crate::bundle::APP_NAME),
            crate::bundle::app_executable(&app),
        ),
        ("install".to_string(), folder.join("install")),
    ];
    if crate::bundle::has_setup_app(&app) {
        binaries.push((
            format!(
                "{}/{}/{}/Contents/MacOS/{}",
                crate::bundle::APP_NAME,
                crate::bundle::HELPERS,
                crate::bundle::SETUP_APP_NAME,
                crate::bundle::SETUP_EXECUTABLE
            ),
            crate::bundle::setup_executable(&app),
        ));
    }
    for (name, path) in binaries {
        let mut head = [0u8; 8];
        std::io::Read::read_exact(
            &mut std::fs::File::open(&path).map_err(|e| format!("read {name}: {e}"))?,
            &mut head,
        )
        .map_err(|e| format!("read {name}: {e}"))?;
        let arch = vitruvian_relay_connector::update::macho_arch(&head);
        if arch != "arm64" {
            return Err(format!("{name} is built for {arch}, not arm64"));
        }
    }
    Ok(())
}

/// The tarball and its checksum, written to `out`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packaged {
    pub tarball: PathBuf,
    pub checksum: PathBuf,
}

/// How many entries `tar` should write for the folder: it, and everything
/// below it (links counted, not followed).
fn count_entries(p: &Path) -> Result<u64> {
    let meta = std::fs::symlink_metadata(p).map_err(|e| format!("read {}: {e}", p.display()))?;
    let mut n = 1;
    if meta.is_dir() {
        for e in std::fs::read_dir(p).map_err(|e| format!("read {}: {e}", p.display()))? {
            n += count_entries(&e.map_err(|e| format!("read {}: {e}", p.display()))?.path())?;
        }
    }
    Ok(n)
}

/// `tar`s the release folder (the one `assemble` returned) into
/// `out/vrelay-<v>-darwin-arm64.tar.gz` and writes the `.sha256` beside it, in
/// the form `shasum -a 256` prints.
///
/// The archive is **plain ustar** (`--format ustar`, no extended attributes, no
/// AppleDouble files): only files, folders and symlinks, with no PAX or GNU
/// extension headers, so that the updater's reader and `tar` read it the same
/// way (see `vitruvian_relay_connector::tarcheck`). What ustar cannot hold (a
/// path over its 255 bytes, a link target over 100) is an error here, never a
/// fallback to another format: `tar` only warns about such an entry and leaves
/// it out, so any warning is an error, and the archive must hold exactly as
/// many entries as the folder does and pass the updater's own reader.
pub fn pack(folder: &Path, version: &Version, out: &Path, tar: &Path) -> Result<Packaged> {
    std::fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let tarball = out.join(tarball_name(version));
    let checksum = out.join(checksum_name(version));
    let parent = folder.parent().ok_or("the release folder has no parent")?;
    let name = folder
        .file_name()
        .ok_or("the release folder has no name")?
        .to_owned();
    let _ = std::fs::remove_file(&tarball);
    let refuse = |why: String| {
        let _ = std::fs::remove_file(&tarball);
        Err(why)
    };
    let made = Command::new(tar)
        .args(["--format", "ustar", "--no-xattrs", "-czf"])
        .arg(&tarball)
        .arg("-C")
        .arg(parent)
        .arg(&name)
        // macOS's tar would otherwise add ._ files for extended attributes.
        .env("COPYFILE_DISABLE", "1")
        .output()
        .map_err(|e| format!("cannot run {}: {e}", tar.display()))?;
    if !made.status.success() || !made.stderr.is_empty() {
        return refuse(format!(
            "tar could not write the release as plain ustar (a path or a link target too long \
             for it, or a warning): {}",
            String::from_utf8_lossy(&made.stderr).trim()
        ));
    }
    let top = folder_name(version);
    let said = match inspect_file(&tarball, &LIMITS, &top) {
        Ok(s) => s,
        Err(e) => {
            return refuse(format!(
                "the tarball is not one the updater would unpack: {e}"
            ))
        }
    };
    let want = count_entries(folder)?;
    if said.entries != want {
        return refuse(format!(
            "the tarball holds {} entries but the folder holds {want}: tar left some out",
            said.entries
        ));
    }
    let sum = sha256_file(&tarball)?;
    std::fs::write(&checksum, format!("{sum}  {}\n", tarball_name(version)))
        .map_err(|e| format!("write {}: {e}", checksum.display()))?;
    Ok(Packaged { tarball, checksum })
}
