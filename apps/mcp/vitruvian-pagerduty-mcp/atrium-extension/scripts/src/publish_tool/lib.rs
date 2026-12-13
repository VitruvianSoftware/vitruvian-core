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

//! Vitruvian PagerDuty's `:publish-tool`: the shared Atrium extension packager
//! (`//packages/atrium-extension-scripts`) with this extension's names.

use atrium_extension_scripts::publish::{self, Extension};

pub const EXTENSION: Extension = Extension {
    package: "apps/mcp/vitruvian-pagerduty-mcp/atrium-extension",
    tag_prefix: "vitruvian-pagerduty-mcp-v",
    folder: "vitruvian-pagerduty",
    asset_prefix: "VitruvianPagerDuty",
    display_name: "Vitruvian PagerDuty",
    build_flags: &["--config=macos-app"],
};

pub fn derive_version(tag: &str) -> String {
    EXTENSION.derive_version(tag)
}

pub fn run(args: &[String]) -> i32 {
    publish::run(&EXTENSION, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn test_derive_version_with_prefix() {
        assert_eq!(derive_version("vitruvian-pagerduty-mcp-v0.2.3"), "0.2.3");
    }

    #[test]
    fn test_derive_version_without_prefix() {
        assert_eq!(derive_version("0.2.3"), "0.2.3");
    }

    #[test]
    fn test_asset_name() {
        assert_eq!(
            EXTENSION.asset_name("0.2.3"),
            "VitruvianPagerDuty-0.2.3-tool.zip"
        );
    }

    #[test]
    fn test_builds_this_packages_tool_folder() {
        let args = EXTENSION.build_args(None);
        assert_eq!(
            args.last().unwrap(),
            "//apps/mcp/vitruvian-pagerduty-mcp/atrium-extension:tool-folder"
        );
        assert_eq!(
            EXTENSION.built_dir(Path::new("/r")),
            PathBuf::from("/r/bazel-bin/apps/mcp/vitruvian-pagerduty-mcp/atrium-extension/built/vitruvian-pagerduty")
        );
    }

    #[test]
    fn test_root_is_above_the_package() {
        assert_eq!(
            EXTENSION.root_from_tool_dir(Path::new(
                "/w/apps/mcp/vitruvian-pagerduty-mcp/atrium-extension"
            )),
            PathBuf::from("/w")
        );
    }

    #[test]
    fn test_package_holds_the_manifest() {
        // Bazel runs tests from the workspace root of the runfiles tree.
        let manifest = Path::new("apps/mcp/vitruvian-pagerduty-mcp/atrium-extension")
            .join("vitruvian-tool.json");
        assert!(manifest.exists(), "{} is missing", manifest.display());
    }

    #[test]
    fn test_builds_for_the_mac_app() {
        assert_eq!(EXTENSION.build_flags, ["--config=macos-app"]);
    }
}
