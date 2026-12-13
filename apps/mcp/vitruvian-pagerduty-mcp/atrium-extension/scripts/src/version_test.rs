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

//! Holds `vitruvian-tool.json` to `release-please`'s JSON layout and keeps
//! its version in lockstep with `release-please-config.json`,
//! `.release-please-manifest.json`, and `src/main.rs`. The check itself is
//! `atrium_extension_scripts::version`.

use atrium_extension_scripts::version::{assert_lockstep_from_env, Lockstep, VersionLine};

// release-please treats apps/mcp/vitruvian-pagerduty-mcp as the package, so
// the manifest is one folder down.
const LOCKSTEP: Lockstep = Lockstep {
    manifest_path_in_package: "atrium-extension/vitruvian-tool.json",
    version_lines: &[VersionLine {
        path_env: "MAIN_RS_PATH",
        label: "src/main.rs",
        template: "const VERSION: &str = \"{version}\"; // x-release-please-version",
    }],
};

#[test]
fn version_and_layout_checks_pass() {
    assert_lockstep_from_env(&LOCKSTEP);
}
