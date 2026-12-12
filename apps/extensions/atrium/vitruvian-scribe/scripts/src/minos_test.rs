// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! The built bin/tool must run on every Mac Vitruvian Atrium runs on.

use std::path::PathBuf;

use catalog::macho;

fn runfile(var: &str) -> PathBuf {
    PathBuf::from(std::env::var(var).unwrap_or_else(|_| panic!("{var} must be set")))
}

fn app_oldest() -> macho::Version {
    let info = runfile("APP_INFO_PATH");
    let root = info
        .to_str()
        .expect("utf-8 path")
        .strip_suffix(catalog::bump::APP_INFO)
        .expect("APP_INFO_PATH ends in the app's Info.plist path")
        .to_string();
    catalog::bump::app_oldest_macos(&root).expect("read LSMinimumSystemVersion")
}

#[test]
fn bin_tool_runs_on_the_apps_oldest_macos() {
    let oldest = app_oldest();
    let tool = runfile("TOOL_PATH");
    let data = std::fs::read(&tool).expect("read bin/tool");
    let slices = macho::macho_slices(&data)
        .expect("bin/tool is a readable Mach-O")
        .expect("bin/tool is a Mach-O");
    assert!(!slices.is_empty(), "bin/tool has no architectures");
    for (arch, needs) in slices {
        let needs = needs.unwrap_or_else(|| panic!("bin/tool ({arch}) names no oldest macOS"));
        assert!(
            needs <= oldest,
            "bin/tool ({arch}) needs macOS {}; the app runs on macOS {}, so catalog-bump would refuse it",
            macho::version_text(needs),
            macho::version_text(oldest),
        );
    }
}

// Frameworks newer than the app's oldest macOS. bin/tool may use them only behind
// an availability check, so each must be a weak load (LC_LOAD_WEAK_DYLIB): a plain
// load would stop bin/tool from starting at all on an older Mac.
const NEWER_FRAMEWORKS: &[&str] = &["/FoundationModels.framework/"];

const LC_LOAD_DYLIB: u32 = 0xc;
const LC_LOAD_WEAK_DYLIB: u32 = 0x8000_0018;
const MH_MAGIC_64: u32 = 0xfeed_facf;

fn le32(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(d[at..at + 4].try_into().expect("4 bytes"))
}

fn be32(d: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(d[at..at + 4].try_into().expect("4 bytes"))
}

fn be64(d: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(d[at..at + 8].try_into().expect("8 bytes"))
}

/// Every thin 64-bit image in a thin or universal Mach-O.
fn thin_images(data: &[u8]) -> Vec<&[u8]> {
    match be32(data, 0) {
        0xcafe_babe | 0xcafe_babf => {
            let wide = be32(data, 0) == 0xcafe_babf;
            let count = be32(data, 4) as usize;
            let entry = if wide { 32 } else { 20 };
            (0..count)
                .map(|i| {
                    let at = 8 + i * entry;
                    let (offset, size) = if wide {
                        (be64(data, at + 8) as usize, be64(data, at + 16) as usize)
                    } else {
                        (be32(data, at + 8) as usize, be32(data, at + 12) as usize)
                    };
                    &data[offset..offset + size]
                })
                .collect()
        }
        _ => vec![data],
    }
}

/// Each loaded dylib's path and whether its load is weak.
fn dylib_loads(image: &[u8]) -> Vec<(String, bool)> {
    assert_eq!(
        le32(image, 0),
        MH_MAGIC_64,
        "bin/tool slice is not a 64-bit Mach-O"
    );
    let ncmds = le32(image, 16) as usize;
    let mut at = 32;
    let mut loads = Vec::new();
    for _ in 0..ncmds {
        let cmd = le32(image, at);
        let size = le32(image, at + 4) as usize;
        if cmd == LC_LOAD_DYLIB || cmd == LC_LOAD_WEAK_DYLIB {
            let name_at = at + le32(image, at + 8) as usize;
            let raw = &image[name_at..at + size];
            let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            loads.push((
                String::from_utf8_lossy(&raw[..end]).into_owned(),
                cmd == LC_LOAD_WEAK_DYLIB,
            ));
        }
        at += size;
    }
    loads
}

#[test]
fn frameworks_newer_than_the_apps_oldest_macos_load_weakly() {
    let tool = runfile("TOOL_PATH");
    let data = std::fs::read(&tool).expect("read bin/tool");
    for image in thin_images(&data) {
        for (path, weak) in dylib_loads(image) {
            if NEWER_FRAMEWORKS.iter().any(|f| path.contains(f)) {
                assert!(
                    weak,
                    "bin/tool loads {path} strongly; it must be weak (-weak_framework)"
                );
            }
        }
    }
}
