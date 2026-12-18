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

//! Vitruvian Telemetry's `:publish-tool`: the shared Atrium extension packager
//! (`//packages/atrium-extension-scripts`) with this extension's names.

use atrium_extension_scripts::publish::{self, Extension};

pub const EXTENSION: Extension = Extension {
    package: "apps/extensions/atrium/vitruvian-telemetry",
    tag_prefix: "vitruvian-telemetry-v",
    folder: "vitruvian-telemetry",
    asset_prefix: "VitruvianTelemetry",
    display_name: "Vitruvian Telemetry",
    build_flags: &[],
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
        assert_eq!(derive_version("vitruvian-telemetry-v1.2.3"), "1.2.3");
    }

    #[test]
    fn test_derive_version_without_prefix() {
        assert_eq!(derive_version("1.2.3"), "1.2.3");
    }

    #[test]
    fn test_asset_name() {
        assert_eq!(
            EXTENSION.asset_name("1.2.3"),
            "VitruvianTelemetry-1.2.3-tool.zip"
        );
    }

    #[test]
    fn test_builds_this_packages_tool_folder() {
        let args = EXTENSION.build_args(None);
        assert_eq!(
            args.last().unwrap(),
            "//apps/extensions/atrium/vitruvian-telemetry:tool-folder"
        );
        assert_eq!(
            EXTENSION.built_dir(Path::new("/r")),
            PathBuf::from(
                "/r/bazel-bin/apps/extensions/atrium/vitruvian-telemetry/built/vitruvian-telemetry"
            )
        );
    }

    #[test]
    fn test_root_is_above_the_package() {
        assert_eq!(
            EXTENSION
                .root_from_tool_dir(Path::new("/w/apps/extensions/atrium/vitruvian-telemetry")),
            PathBuf::from("/w")
        );
    }

    #[test]
    fn test_package_holds_the_manifest() {
        let manifest =
            Path::new("apps/extensions/atrium/vitruvian-telemetry").join("vitruvian-tool.json");
        assert!(manifest.exists(), "{} is missing", manifest.display());
    }

    #[test]
    fn test_builds_without_the_mac_app_config() {
        assert!(EXTENSION.build_flags.is_empty());
    }
}
