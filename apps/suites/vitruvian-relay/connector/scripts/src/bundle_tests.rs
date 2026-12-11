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

//! The `Vitruvian Desktop Relay.app` bundle: the Info.plist's identity and usage
//! strings, and the layout `assemble_app` makes.

use crate::bundle::*;
use crate::layout::test_dir;
use std::os::unix::fs::PermissionsExt;

/// The 20 usage keys and their `<X>`, typed out again here from the plan so a
/// typo in `USAGE` or in the template fails.
const EXPECTED: [(&str, &str); 20] = [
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

fn sentence(x: &str) -> String {
    format!(
        "A program that an AI app runs on this Mac through Vitruvian Desktop Relay wants to {x}. \
         Vitruvian Desktop Relay does not do this by itself."
    )
}

/// The (key, value) pairs of a plist's top-level dictionary, in order, however
/// the whitespace between the tags falls. A `<string>` value is its text;
/// `<true/>` and `<false/>` are `true` and `false`.
fn pairs(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<key>") {
        rest = &rest[i + "<key>".len()..];
        let end = rest.find("</key>").expect("a key is closed");
        let key = rest[..end].to_string();
        rest = rest[end + "</key>".len()..].trim_start();
        let value = if let Some(r) = rest.strip_prefix("<string>") {
            let end = r.find("</string>").expect("a string is closed");
            rest = &r[end..];
            r[..end].to_string()
        } else if let Some(r) = rest.strip_prefix("<true/>") {
            rest = r;
            "true".to_string()
        } else if let Some(r) = rest.strip_prefix("<false/>") {
            rest = r;
            "false".to_string()
        } else {
            panic!("no value after {key}: {}", &rest[..rest.len().min(40)]);
        };
        out.push((key, value));
    }
    out
}

fn value(xml: &str, key: &str) -> Option<String> {
    pairs(xml)
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

#[test]
fn the_pair_reader_ignores_whitespace() {
    let xml = "<dict><key>A</key><string>a b</string>\n\n  <key>B</key>\r\n\t\t<true/><key>C</key> <string>c</string></dict>";
    let got = pairs(xml);
    let want = [("A", "a b"), ("B", "true"), ("C", "c")];
    assert_eq!(got.len(), want.len());
    for ((k, v), (wk, wv)) in got.iter().zip(want) {
        assert_eq!((k.as_str(), v.as_str()), (wk, wv));
    }
}

#[test]
fn the_constants_are_the_planned_ones() {
    assert_eq!(APP_NAME, "Vitruvian Desktop Relay.app");
    assert_eq!(BUNDLE_ID, "dev.vitruvian.vrelay");
    assert_eq!(USAGE, EXPECTED.as_slice());
}

#[test]
fn info_plist_has_identity() {
    let p = render_info_plist("0.2.0");
    for (key, want) in [
        ("CFBundleIdentifier", BUNDLE_ID),
        ("CFBundleExecutable", "vrelay"),
        ("CFBundleName", "Vitruvian Desktop Relay"),
        ("CFBundleDisplayName", "Vitruvian Desktop Relay"),
        ("CFBundlePackageType", "APPL"),
        ("LSMinimumSystemVersion", "14.0"),
        ("CFBundleIconFile", "AppIcon"),
    ] {
        assert_eq!(value(&p, key).as_deref(), Some(want), "{key}:\n{p}");
    }
    assert_eq!(
        value(&p, "LSUIElement").as_deref(),
        Some("true"),
        "LSUIElement:\n{p}"
    );
}

#[test]
fn info_plist_has_every_usage_string() {
    let p = render_info_plist("0.2.0");
    for (key, x) in EXPECTED {
        // The plain apostrophe only: no `&apos;` or `&#39;`.
        assert_eq!(
            value(&p, key),
            Some(sentence(x)),
            "{key} is missing or wrong:\n{p}"
        );
    }
    // No usage key beyond the 20.
    let usage_keys = pairs(&p)
        .iter()
        .filter(|(k, _)| k.ends_with("UsageDescription"))
        .count();
    assert_eq!(usage_keys, EXPECTED.len());
}

#[test]
fn version_is_substituted() {
    let p = render_info_plist("0.2.0");
    assert_eq!(p.matches("<string>0.2.0</string>").count(), 2);
    assert!(!p.contains("@VERSION@"));
    assert_eq!(
        value(&p, "CFBundleShortVersionString").as_deref(),
        Some("0.2.0")
    );
    assert_eq!(value(&p, "CFBundleVersion").as_deref(), Some("0.2.0"));
}

#[test]
fn assemble_app_lays_out_bundle() {
    let dir = test_dir("bundle-layout");
    let vrelay = dir.join("vrelay-in");
    std::fs::write(&vrelay, b"\xcf\xfa\xed\xfe pretend binary").unwrap();
    std::fs::set_permissions(&vrelay, std::fs::Permissions::from_mode(0o600)).unwrap();
    let out = dir.join("out");
    std::fs::create_dir_all(&out).unwrap();

    let app = assemble_app(&out, &vrelay, "0.2.0").unwrap();
    assert_eq!(app, out.join("Vitruvian Desktop Relay.app"));

    let exe = app_executable(&app);
    assert_eq!(exe, app.join("Contents/MacOS/vrelay"));
    assert_eq!(
        std::fs::read(&exe).unwrap(),
        std::fs::read(&vrelay).unwrap()
    );
    assert_eq!(
        std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
        0o755
    );

    let contents = app.join("Contents");
    assert_eq!(
        std::fs::read_to_string(contents.join("Info.plist")).unwrap(),
        render_info_plist("0.2.0")
    );
    assert_eq!(
        std::fs::read(contents.join("PkgInfo")).unwrap(),
        b"APPL????"
    );
    let icon = std::fs::read(contents.join("Resources/AppIcon.icns")).unwrap();
    assert_eq!(&icon[..4], b"icns", "AppIcon.icns is not an icon file");
}

#[test]
fn assemble_app_refuses_existing() {
    let dir = test_dir("bundle-existing");
    let vrelay = dir.join("vrelay-in");
    std::fs::write(&vrelay, b"x").unwrap();
    assemble_app(&dir, &vrelay, "0.2.0").unwrap();
    let again = assemble_app(&dir, &vrelay, "0.2.0").unwrap_err();
    assert!(again.contains("already exists"), "{again}");
}

#[test]
fn a_failed_assemble_leaves_no_app_and_a_retry_works() {
    let dir = test_dir("bundle-failed");
    let missing = dir.join("no-such-vrelay");
    let err = assemble_app(&dir, &missing, "0.2.0").unwrap_err();
    assert!(err.contains("copy"), "{err}");
    assert!(
        std::fs::symlink_metadata(dir.join(APP_NAME)).is_err(),
        "a partial app was left behind"
    );
    // The retry is not refused with "already exists".
    let vrelay = dir.join("vrelay-in");
    std::fs::write(&vrelay, b"x").unwrap();
    assert!(assemble_app(&dir, &vrelay, "0.2.0").is_ok());
}
