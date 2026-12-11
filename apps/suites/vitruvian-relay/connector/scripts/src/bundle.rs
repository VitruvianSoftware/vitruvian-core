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

//! `Vitruvian Desktop Relay.app`: the bundle vrelay runs from, so that the macOS
//! privacy dialogs (Files and Folders, Automation, and the rest) name a real
//! app instead of a bare binary.
//!
//! The bundle's executable is `vrelay` itself. [`assemble_app`] lays out the
//! folders around it; it does not sign anything (that is
//! [`crate::package::sign_app`]'s job, and it runs after the bundle is
//! complete).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The bundle's folder name.
pub const APP_NAME: &str = "Vitruvian Desktop Relay.app";
/// `CFBundleIdentifier`. The same as the code-signing identifier
/// ([`crate::IDENTIFIER`]), so a grant follows the signed app.
pub const BUNDLE_ID: &str = "dev.vitruvian.vrelay";

/// The Info.plist template; `@VERSION@` appears twice.
const INFO_PLIST_IN: &str = include_str!("../macos/Info.plist.in");
const ICON: &[u8] = include_bytes!("../macos/AppIcon.icns");

/// The hardened-runtime entitlements the app and the top-level `vrelay` are
/// signed with (`codesign --entitlements`). Without them macOS refuses, with
/// no dialog, the prompts a hardened program may trigger (AppleScript, the
/// camera, contacts, ...), for the app and for the programs it runs.
pub const ENTITLEMENTS: &str = include_str!("../macos/vrelay.entitlements");

/// [`ENTITLEMENTS`] written to a file of its own, for `codesign` to read.
/// The folder holding it is private to this process and removed when this
/// is dropped.
pub struct EntitlementsFile {
    dir: PathBuf,
    pub path: PathBuf,
}

impl EntitlementsFile {
    pub fn write() -> Result<EntitlementsFile, String> {
        use std::os::unix::fs::DirBuilderExt;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        for n in 0..100u32 {
            let dir = std::env::temp_dir().join(format!(
                "vrelay-entitlements-{}-{nanos:x}-{n}",
                std::process::id()
            ));
            match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => {
                    let path = dir.join("vrelay.entitlements");
                    let file = EntitlementsFile { dir, path };
                    // On failure the drop removes the folder.
                    std::fs::write(&file.path, ENTITLEMENTS)
                        .map_err(|e| format!("write {}: {e}", file.path.display()))?;
                    return Ok(file);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("create {}: {e}", dir.display())),
            }
        }
        Err("could not make a folder for the entitlements file".into())
    }
}

impl Drop for EntitlementsFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Every privacy usage key in the Info.plist, with the phrase that ends its
/// sentence: "A program that an AI app runs on this Mac through Vitruvian
/// Desktop Relay wants to `<phrase>`. Vitruvian Desktop Relay does not do this by
/// itself." The template carries the full sentences; a test checks that they
/// agree with this table.
pub const USAGE: &[(&str, &str)] = &[
    (
        "NSDesktopFolderUsageDescription",
        "open files in your Desktop folder",
    ),
    (
        "NSDocumentsFolderUsageDescription",
        "open files in your Documents folder",
    ),
    (
        "NSDownloadsFolderUsageDescription",
        "open files in your Downloads folder",
    ),
    (
        "NSRemovableVolumesUsageDescription",
        "open files on removable drives",
    ),
    (
        "NSNetworkVolumesUsageDescription",
        "open files on network drives",
    ),
    (
        "NSAppleEventsUsageDescription",
        "control other apps with AppleScript",
    ),
    ("NSCameraUsageDescription", "use your camera"),
    ("NSMicrophoneUsageDescription", "use your microphone"),
    ("NSContactsUsageDescription", "read your contacts"),
    ("NSCalendarsUsageDescription", "read your calendars"),
    (
        "NSCalendarsFullAccessUsageDescription",
        "read and change your calendars",
    ),
    (
        "NSCalendarsWriteOnlyAccessUsageDescription",
        "add events to your calendars",
    ),
    ("NSRemindersUsageDescription", "read your reminders"),
    (
        "NSRemindersFullAccessUsageDescription",
        "read and change your reminders",
    ),
    ("NSPhotoLibraryUsageDescription", "use your photo library"),
    ("NSLocationUsageDescription", "know your location"),
    ("NSLocationWhenInUseUsageDescription", "know your location"),
    ("NSBluetoothAlwaysUsageDescription", "use Bluetooth"),
    (
        "NSLocalNetworkUsageDescription",
        "find and connect to devices on your local network",
    ),
    (
        "NSAudioCaptureUsageDescription",
        "record your system's audio",
    ),
];

/// The Info.plist for `version`.
pub fn render_info_plist(version: &str) -> String {
    INFO_PLIST_IN.replace("@VERSION@", &crate::xml_escape(version))
}

/// The executable inside the bundle at `app`.
pub fn app_executable(app: &Path) -> PathBuf {
    app.join("Contents/MacOS/vrelay")
}

/// Makes `dir/Vitruvian Desktop Relay.app` around a copy of `vrelay`: the executable
/// (mode 0755), `Info.plist`, `PkgInfo` and `Resources/AppIcon.icns`. Returns
/// the app's path. Refuses if the app is already there, so a half-replaced
/// bundle is never mixed with a new one.
pub fn assemble_app(dir: &Path, vrelay: &Path, version: &str) -> Result<PathBuf, String> {
    let app = dir.join(APP_NAME);
    if std::fs::symlink_metadata(&app).is_ok() {
        return Err(format!("{} already exists", app.display()));
    }
    // Anything that fails from here leaves nothing behind, so a retry is not
    // refused with "already exists". The app did not exist a moment ago, so
    // removing it removes only what this call made.
    if let Err(e) = lay_out(&app, vrelay, version) {
        let _ = std::fs::remove_dir_all(&app);
        return Err(e);
    }
    Ok(app)
}

/// The files of the bundle at `app`, which must not exist yet.
fn lay_out(app: &Path, vrelay: &Path, version: &str) -> Result<(), String> {
    let io = |what: &str, p: &Path, e: std::io::Error| format!("{what} {}: {e}", p.display());
    let exe = app_executable(app);
    let contents = app.join("Contents");
    let resources = contents.join("Resources");
    for d in [exe.parent().expect("has a parent"), &resources] {
        std::fs::create_dir_all(d).map_err(|e| io("create", d, e))?;
    }
    std::fs::copy(vrelay, &exe)
        .map_err(|e| format!("copy {} to {}: {e}", vrelay.display(), exe.display()))?;
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| io("chmod", &exe, e))?;
    let plist = render_info_plist(version);
    let files: [(PathBuf, &[u8]); 3] = [
        (contents.join("Info.plist"), plist.as_bytes()),
        (contents.join("PkgInfo"), b"APPL????"),
        (resources.join("AppIcon.icns"), ICON),
    ];
    for (path, bytes) in files {
        std::fs::write(&path, bytes).map_err(|e| io("write", &path, e))?;
    }
    Ok(())
}
