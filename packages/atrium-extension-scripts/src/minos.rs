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

//! The `:minos_test` check every Vitruvian Atrium extension runs.
//!
//! The built `bin/tool` must run on every Mac Vitruvian Atrium runs on.
//! catalog-bump reads each program's oldest macOS (`LC_BUILD_VERSION` minos)
//! and refuses a release whose program needs a newer macOS than the app's
//! `LSMinimumSystemVersion`. This runs the same reader (`//catalog`) on the
//! program before a release is cut, so the refusal shows up in a test.
//!
//! The app's oldest macOS comes from `catalog::bump::APP_OLDEST_MACOS`, not
//! from the app's Info.plist: `//catalog:catalog_test` holds the two equal,
//! and the test then does not depend on the app's package. If it did, every
//! change to the app would wake the Mac unit that runs this test.

use std::path::PathBuf;

use catalog::macho::{self, Slice, Version};

fn runfile(var: &str) -> PathBuf {
    PathBuf::from(std::env::var(var).unwrap_or_else(|_| panic!("{var} must be set")))
}

/// One line per architecture that needs a newer macOS than `oldest`, or
/// names none. An empty slice list is a problem too.
pub fn minos_problems(slices: &[Slice], oldest: Version) -> Vec<String> {
    if slices.is_empty() {
        return vec!["bin/tool has no architectures".to_string()];
    }
    let mut problems = Vec::new();
    for (arch, needs) in slices {
        match needs {
            None => problems.push(format!("bin/tool ({arch}) names no oldest macOS")),
            Some(needs) if *needs > oldest => problems.push(format!(
                "bin/tool ({arch}) needs macOS {}; the app runs on macOS {}, so catalog-bump would refuse it",
                macho::version_text(*needs),
                macho::version_text(oldest),
            )),
            Some(_) => {}
        }
    }
    problems
}

/// The whole `:minos_test`: reads `TOOL_PATH` (the built `bin/tool`) and
/// panics if it needs a newer macOS than `catalog::bump::APP_OLDEST_MACOS`.
pub fn assert_runs_on_apps_oldest_macos_from_env() {
    assert_program_runs_on_apps_oldest_macos("TOOL_PATH");
}

/// The same check for another program an extension ships beside bin/tool
/// (`var` names the environment variable holding its runfiles path).
pub fn assert_program_runs_on_apps_oldest_macos(var: &str) {
    let oldest = catalog::bump::APP_OLDEST_MACOS;

    let program = runfile(var);
    let data =
        std::fs::read(&program).unwrap_or_else(|e| panic!("read {}: {e}", program.display()));
    let slices = macho::macho_slices(&data)
        .unwrap_or_else(|e| panic!("{} is not a readable Mach-O: {e}", program.display()))
        .unwrap_or_else(|| panic!("{} is not a Mach-O", program.display()));
    let problems = minos_problems(&slices, oldest);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_or_equal_minimums_pass() {
        let slices = vec![
            ("arm64".to_string(), Some((14, 0, 0))),
            ("x86_64".to_string(), Some((13, 5, 0))),
        ];
        assert!(minos_problems(&slices, (14, 0, 0)).is_empty());
    }

    #[test]
    fn a_newer_minimum_is_refused() {
        let slices = vec![
            ("arm64".to_string(), Some((15, 1, 0))),
            ("x86_64".to_string(), Some((14, 0, 0))),
        ];
        let p = minos_problems(&slices, (14, 0, 0));
        assert_eq!(p.len(), 1);
        assert!(
            p[0].starts_with("bin/tool (arm64) needs macOS 15.1"),
            "{p:?}"
        );
        assert!(p[0].contains("so catalog-bump would refuse it"));
    }

    #[test]
    fn a_missing_minimum_is_refused() {
        let slices = vec![("arm64".to_string(), None)];
        assert_eq!(
            minos_problems(&slices, (14, 0, 0)),
            ["bin/tool (arm64) names no oldest macOS"]
        );
    }

    #[test]
    fn no_architectures_is_refused() {
        assert_eq!(
            minos_problems(&[], (14, 0, 0)),
            ["bin/tool has no architectures"]
        );
    }
}
