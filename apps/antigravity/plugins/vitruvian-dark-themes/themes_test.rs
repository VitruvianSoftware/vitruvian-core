// Copyright (c) 2026 VitruvianSoftware
// SPDX-License-Identifier: MIT

//! Validates the vitruvian-dark-themes plugin manifest, release-please metadata,
//! theme JSON files, and embedded SVG wallpaper size/XML constraints.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;

const PKG: &str = env!("PLUGIN_PKG");
const MAX_THEME_BYTES: usize = 64 * 1024;
const MAX_SVG_BYTES: usize = 512 * 1024;

fn repo_path(rel: &str) -> PathBuf {
    let direct = PathBuf::from(rel);
    if direct.exists() {
        return direct;
    }
    if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
        let ws = std::env::var("TEST_WORKSPACE").unwrap_or_else(|_| "_main".to_string());
        let candidate = PathBuf::from(srcdir).join(ws).join(rel);
        if candidate.exists() {
            return candidate;
        }
    }
    direct
}

fn plugin_path(rel: &str) -> PathBuf {
    repo_path(&format!("{PKG}/{rel}"))
}

#[test]
fn manifest_and_release_metadata_match() {
    let plugin_text = fs::read_to_string(plugin_path("plugin.json")).expect("read plugin.json");
    let plugin: Value = serde_json::from_str(&plugin_text).expect("valid plugin.json");
    assert_eq!(
        plugin.get("name").and_then(|v| v.as_str()),
        Some("vitruvian-dark-themes")
    );
    let version = plugin
        .get("version")
        .and_then(|v| v.as_str())
        .expect("version in plugin.json");

    let manifest_text = fs::read_to_string(plugin_path(".release-please-manifest.json"))
        .expect("read .release-please-manifest.json");
    let manifest: Value = serde_json::from_str(&manifest_text).expect("valid manifest");
    assert_eq!(manifest.get(PKG).and_then(|v| v.as_str()), Some(version));

    let changelog = fs::read_to_string(plugin_path("CHANGELOG.md")).expect("read CHANGELOG.md");
    assert!(
        changelog.contains(&format!("## {version}")),
        "CHANGELOG.md missing heading for {version}"
    );
}

#[test]
fn themes_and_svg_wallpapers_meet_antigravity_limits() {
    let themes_dir = plugin_path("themes");
    let mut count = 0;

    for entry in fs::read_dir(&themes_dir).expect("read themes/") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        count += 1;
        let bytes = fs::read(&path).expect("read theme json");
        assert!(
            bytes.len() <= MAX_THEME_BYTES,
            "{} exceeds 64 KiB ({} bytes)",
            path.display(),
            bytes.len()
        );
        let theme: Value = serde_json::from_slice(&bytes).expect("valid theme JSON");
        assert_eq!(theme.get("mode").and_then(|v| v.as_str()), Some("dark"));
        assert!(theme.get("label").and_then(|v| v.as_str()).is_some());

        if let Some(wallpapers) = theme.get("wallpapers").and_then(|v| v.as_object()) {
            for (surface, cfg) in wallpapers {
                let src = cfg
                    .get("src")
                    .and_then(|v| v.as_str())
                    .unwrap_or_else(|| panic!("missing src for surface {surface}"));
                assert!(
                    !src.starts_with('/') && !src.contains(".."),
                    "wallpaper src must be relative inside plugin: {src}"
                );
                let asset = plugin_path(src);
                let asset_bytes = fs::read(&asset)
                    .unwrap_or_else(|e| panic!("failed to read wallpaper {src}: {e}"));
                if src.ends_with(".svg") {
                    assert!(
                        asset_bytes.len() <= MAX_SVG_BYTES,
                        "{src} exceeds 512 KiB ({} bytes)",
                        asset_bytes.len()
                    );
                    let text = std::str::from_utf8(&asset_bytes).expect("UTF-8 SVG");
                    assert!(
                        text.trim_start().starts_with("<svg ")
                            && text.contains("http://www.w3.org/2000/svg"),
                        "{src} missing valid <svg xmlns> root"
                    );
                    assert!(!text.contains("<!DOCTYPE"), "{src} must not contain a DTD");
                }
            }
        }
    }

    assert_eq!(count, 6, "expected 3 dark theme presets, each with a v2");
}

/// WCAG contrast between two opaque `#rrggbb` colors.
fn contrast(a: &str, b: &str) -> f64 {
    let luminance = |hex: &str| {
        let channel = |i: usize| {
            let c = f64::from(u8::from_str_radix(&hex[i..i + 2], 16).expect("hex color")) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Thresholds from Antigravity's own theme guide.
#[test]
fn v2_colors_stay_readable() {
    for id in ["vitruvian-drafting-v2", "abrial-radar-v2", "k3s-mesh-v2"] {
        let text =
            fs::read_to_string(plugin_path(&format!("themes/{id}.json"))).expect("read theme");
        let theme: Value = serde_json::from_str(&text).expect("valid theme JSON");
        let seed = |k: &str| {
            theme["seeds"][k]
                .as_str()
                .unwrap_or_else(|| panic!("{id}: no {k}"))
        };
        for surface in ["background", "card", "sidebar"] {
            let body = contrast(seed("foreground"), seed(surface));
            assert!(body >= 4.5, "{id}: foreground on {surface} is {body:.2}");
            for accent in ["codeForeground", "link", "success", "warning", "error"] {
                let c = contrast(seed(accent), seed(surface));
                assert!(c >= 3.0, "{id}: {accent} on {surface} is {c:.2}");
            }
            for (token, color) in theme["syntax"].as_object().expect("syntax") {
                let c = contrast(color.as_str().expect("color"), seed(surface));
                assert!(c >= 3.0, "{id}: syntax.{token} on {surface} is {c:.2}");
            }
        }
    }
}
