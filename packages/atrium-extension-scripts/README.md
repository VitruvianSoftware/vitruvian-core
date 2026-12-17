# atrium-extension-scripts

## What it gives you

The release plumbing every Vitruvian Atrium extension used to copy, as one
standard-library-only Rust crate (`atrium_extension_scripts`):

- `publish`: the whole `:publish-tool` program. It builds the extension's
  `:tool-folder`, checks `bin/tool` is a Mac program, zips the folder as
  `<AssetPrefix>-<version>-tool.zip`, writes its `.sha256`, and attaches both
  to the GitHub Release named by `TAG` (`--dry-run`, or no `TAG`, stops before
  the upload). An extension describes itself with one `Extension` value.
- `version`: the `:version_test` check. `vitruvian-tool.json` must be in the
  layout release-please writes, carry an `X.Y.Z` version, match
  `.release-please-manifest.json` (or `initial-version` before the first
  release), be updated by release-please-config.json's `extra-files`, and
  match any source file that also carries the version (`VersionLine`).
- `minos`: the `:minos_test` check. The built `bin/tool` must not need a newer
  macOS than Vitruvian Atrium's `LSMinimumSystemVersion`, read exactly as
  catalog-bump reads it.
- `weak_links`: which dylibs a Mach-O program loads and whether each load is
  weak, for checking that a framework newer than the app's oldest macOS is
  linked with `-weak_framework`.

## When to use it

Use it in every Vitruvian Atrium extension that ships a `vitruvian-tool.json`
and is released through `.github/workflows/_tool-release.yaml`: today
`vitruvian-hub`, `vitruvian-scribe`, `vitruvian-tv` and the
`vitruvian-pagerduty-mcp` Atrium extension. A new extension gets the same
release behavior by writing an `Extension` value and three short test files.

## When not to use it

Do not use it for apps released as signed `.app` bundles or Homebrew packages
(Vitruvian Atrium itself, Vitruvian Code, Vitruvian Speaker), or for tools
whose release asset is not a zipped `vitruvian-tool.json` folder.

## Example

`scripts/src/publish_tool/lib.rs` describes the extension and keeps its own
checks on that description:

```rust
use atrium_extension_scripts::publish::{self, Extension};

pub const EXTENSION: Extension = Extension {
    package: "apps/extensions/atrium/vitruvian-hub",
    tag_prefix: "vitruvian-hub-v",
    folder: "vitruvian-hub",
    asset_prefix: "VitruvianHub",
    display_name: "Vitruvian Hub",
    build_flags: &["--config=macos-app"],
};

pub fn run(args: &[String]) -> i32 {
    publish::run(&EXTENSION, args)
}
```

`scripts/src/version_test.rs`, with a source file that also carries the
version:

```rust
use atrium_extension_scripts::version::{assert_lockstep_from_env, Lockstep, VersionLine};

const LOCKSTEP: Lockstep = Lockstep {
    manifest_path_in_package: "vitruvian-tool.json",
    version_lines: &[VersionLine {
        path_env: "VERSION_SWIFT_PATH",
        label: "Version.swift",
        template: "public static let current = \"{version}\" // x-release-please-version",
    }],
};

#[test]
fn version_and_layout_checks_pass() {
    assert_lockstep_from_env(&LOCKSTEP);
}
```

`scripts/src/minos_test.rs`:

```rust
#[test]
fn bin_tool_runs_on_the_apps_oldest_macos() {
    atrium_extension_scripts::minos::assert_runs_on_apps_oldest_macos_from_env();
}
```

Then:

```sh
bazel test //apps/extensions/atrium/vitruvian-hub:publish_tool_lib_test //apps/extensions/atrium/vitruvian-hub:version_test
bazel run //apps/extensions/atrium/vitruvian-hub:publish-tool -- --dry-run
```

## Depend on it

Add `//packages/atrium-extension-scripts:atrium_extension_scripts` to the
`deps` of the extension's `publish_tool_lib`, `version_test` and `minos_test`
targets. The test targets pass their inputs as environment variables:
`MANIFEST_PATH`, `RP_MANIFEST_PATH`, `RP_CONFIG_PATH` and each
`VersionLine.path_env` for `version`; `TOOL_PATH` for `minos` and
`weak_links`.

`minos` takes the app's oldest macOS from `catalog::bump::APP_OLDEST_MACOS`,
which `//catalog:catalog_test` holds equal to `LSMinimumSystemVersion` in the
app's Info.plist. Do not give a `:minos_test` the Info.plist itself: the test
would then depend on the app's package, and every change to the app would
wake the Mac presubmit unit that runs the test.

## Constraints

- No third-party crates. JSON is read and written with
  `//packages/pycompat/vitruvian-pycompat` and Mach-O versions are read with
  `//catalog:catalog_lib`; both are standard-library-only.
- `publish::run` needs `bazel`, `file`, `zip`, `sha256sum` or `shasum`, and
  (to upload) `gh` on `PATH`, and must run on macOS: it refuses a `bin/tool`
  that is not a Mach-O program.
- `publish::run` reads `TOOL_DIR`, `ROOT`, `BUILD_WORKSPACE_DIRECTORY`, `TAG`,
  `VERSION`, `BUILDBUDDY_API_KEY`, `RUNNER_TEMP` and `GITHUB_REPOSITORY`; the
  release workflow sets `ROOT` and `TOOL_DIR` explicitly.
- `minos` and `weak_links` read a built Mach-O, so the tests that use them are
  macOS-only.
