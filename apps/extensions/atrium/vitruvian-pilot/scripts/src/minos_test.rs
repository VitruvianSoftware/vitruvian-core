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
//!
//! catalog-bump reads each program's oldest macOS (LC_BUILD_VERSION minos)
//! and refuses a release whose program needs a newer macOS than the app's
//! LSMinimumSystemVersion. The check itself is
//! `atrium_extension_scripts::minos`.

#[test]
fn bin_tool_runs_on_the_apps_oldest_macos() {
    atrium_extension_scripts::minos::assert_runs_on_apps_oldest_macos_from_env();
}

#[test]
fn bin_pilot_brain_runs_on_the_apps_oldest_macos() {
    let brain =
        std::path::PathBuf::from(std::env::var("BRAIN_PATH").expect("BRAIN_PATH must be set"));
    let data = std::fs::read(&brain).expect("read bin/pilot-brain");
    let slices = catalog::macho::macho_slices(&data)
        .expect("bin/pilot-brain is a readable Mach-O")
        .expect("bin/pilot-brain is a Mach-O");
    let problems =
        atrium_extension_scripts::minos::minos_problems(&slices, catalog::bump::APP_OLDEST_MACOS);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

// Frameworks newer than the app's oldest macOS. bin/tool may use them only behind
// an availability check, so each must be a weak load (LC_LOAD_WEAK_DYLIB): a plain
// load would stop bin/tool from starting at all on an older Mac.
const NEWER_FRAMEWORKS: &[&str] = &[
    "/FoundationModels.framework/",
    "/ImagePlayground.framework/",
];

#[test]
fn frameworks_newer_than_the_apps_oldest_macos_load_weakly() {
    atrium_extension_scripts::weak_links::assert_weak_loads_from_env(NEWER_FRAMEWORKS);
}
