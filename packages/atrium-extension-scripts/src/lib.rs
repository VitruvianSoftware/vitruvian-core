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

//! Release packaging and release checks shared by every Vitruvian Atrium
//! extension:
//!
//! - [`publish`]: the `:publish-tool` program (build, zip, checksum, upload).
//! - [`version`]: the `:version_test` lockstep between `vitruvian-tool.json`,
//!   release-please, and any source file carrying the version.
//! - [`minos`]: the `:minos_test` check that `bin/tool` runs on the app's
//!   oldest macOS.
//! - [`weak_links`]: which dylibs a Mach-O loads and whether each load is weak.
//!
//! No third-party crates: JSON comes from `vitruvian_pycompat` and Mach-O
//! version reading from `//catalog`, both standard-library-only.

pub mod minos;
pub mod publish;
pub mod version;
pub mod weak_links;

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::PathBuf;

    /// A fresh, empty folder for one test, unique per process.
    pub(crate) fn scratch_dir(name: &str) -> PathBuf {
        let base = std::env::var("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir());
        let dir = base.join(format!(
            "atrium-extension-scripts-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
