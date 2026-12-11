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

//! `bazel run //apps/suites/vitruvian-relay/connector/scripts:package -- --out <dir> [--sign]`
//! writes `vrelay-<version>-darwin-arm64.tar.gz`, its `.sha256` and the Claude
//! Desktop extension `vitruvian-desktop-relay-mcp-<version>.mcpb` to `<dir>`.
//! What it holds, and what `--sign` does, is in `vrelay_install::package`.
//!
//! `--expect-version <v>` fails unless this build is that version (the
//! release workflow passes the tag's, so a release PR that did not move
//! `src/version.rs` cannot ship a tarball named for another version).
//! `--setup-app <zip or .app>` puts the setup window, built by `bazel build
//! --config=macos-app //apps/suites/vitruvian-relay/connector/setup:VitruvianDesktopRelaySetup`
//! (a zip under `bazel-bin`), inside the app, signed before it. Only a stored
//! zip is read: an optimised (`-c opt`) build's zip is compressed, so the
//! release workflow unpacks it with `ditto -x -k` and passes the `.app`.
//! `--allow-any-platform` is for tests: a release is built on an Apple
//! silicon Mac, because the bundled `rg` and node modules are for the Mac
//! that builds them.

use std::path::PathBuf;
use std::time::Duration;

use vitruvian_relay_connector::version::Version;
use vitruvian_relay_connector::Result;
use vrelay_install::mcpb;
use vrelay_install::package::{assemble, check_arm64, pack, seal_and_sign, PackageInputs, Signing};
use vrelay_install::Tools;

const USAGE: &str = "usage: bazel run //apps/suites/vitruvian-relay/connector/scripts:package -- \\
                     --out <dir> [--sign] [--expect-version <x.y.z>] [--setup-app <zip or .app>]";

struct Args {
    out: PathBuf,
    sign: bool,
    expect: Option<Version>,
    any_platform: bool,
    setup_app: Option<PathBuf>,
}

/// A relative path means relative to where the person ran this: under `bazel
/// run` the working folder is the runfiles tree.
fn from_where_run(p: PathBuf) -> PathBuf {
    if p.is_absolute() {
        p
    } else {
        std::env::var_os("BUILD_WORKING_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(p)
    }
}

fn parse(args: &[String]) -> Result<Args> {
    let mut out = None;
    let mut sign = false;
    let mut expect = None;
    let mut any_platform = false;
    let mut setup_app = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            "--sign" => sign = true,
            "--expect-version" => {
                expect = Some(Version::parse(it.next().ok_or(USAGE)?)?);
            }
            "--allow-any-platform" => any_platform = true,
            "--setup-app" => {
                setup_app = Some(from_where_run(PathBuf::from(it.next().ok_or(USAGE)?)))
            }
            _ => return Err(USAGE.into()),
        }
    }
    let out = out.ok_or(USAGE)?;
    // A relative --out means relative to where the person ran it.
    let out = from_where_run(out);
    Ok(Args {
        out,
        sign,
        expect,
        any_platform,
        setup_app,
    })
}

fn run(args: &[String]) -> Result<()> {
    let a = parse(args)?;
    let version = Version::current();
    if let Some(want) = a.expect {
        if want != version {
            return Err(format!(
                "this build is vrelay {version}, not {want}: the release's version.rs \
                 (connector/src/version.rs) was not updated to the tag's version"
            ));
        }
    }
    if !a.any_platform && (std::env::consts::OS, std::env::consts::ARCH) != ("macos", "aarch64") {
        return Err(format!(
            "a release is built on an Apple silicon Mac (this is {}/{}): the bundled \
             ripgrep and node modules are for the Mac that builds them",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    }
    let mut runfiles = Vec::new();
    if let Some(d) = std::env::var_os("RUNFILES_DIR") {
        runfiles.push(PathBuf::from(d));
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut d = exe.into_os_string();
        d.push(".runfiles");
        runfiles.push(PathBuf::from(d));
    }
    let mut inputs = PackageInputs::from_runfiles(&runfiles)?;
    // The setup window comes from a macOS-only Bazel target, so it is named
    // here rather than being a dependency of this program.
    inputs.setup_app = a.setup_app.clone();
    // The stage is beside the output so a rename or copy never crosses disks,
    // and it goes when this does.
    let stage = a.out.join(format!(".stage-{}", std::process::id()));
    std::fs::create_dir_all(&stage).map_err(|e| format!("create {}: {e}", stage.display()))?;
    let done = (|| {
        let folder = assemble(&inputs, &version, &stage)?;
        // A release is for Apple silicon: the binaries are, by their headers.
        if !a.any_platform {
            check_arm64(&folder)?;
        }
        // vrelay and the app are signed first, then sealed into install, then
        // install is signed.
        let tools = Tools::system();
        let signing = if a.sign {
            Signing::DeveloperId {
                tools: &tools,
                backoff: Duration::from_secs(1),
            }
        } else if cfg!(target_os = "macos") {
            Signing::AdHoc(&tools)
        } else {
            Signing::Leave
        };
        let sealed = seal_and_sign(&folder, signing)?;
        let e = &sealed.expected;
        println!(
            "sealed install with node_modules {}{}, vrelay {} and {} {}",
            e.node_modules,
            e.plugin
                .as_ref()
                .map(|p| format!(", plugin {p}"))
                .unwrap_or_else(|| " (no plugin folder)".into()),
            e.vrelay,
            vrelay_install::bundle::APP_NAME,
            e.app
        );
        if inputs.setup_app.is_some() {
            println!("the app holds {}", vrelay_install::bundle::SETUP_APP_NAME);
        }
        match &sealed.signer {
            Some(who) => println!("signed vrelay, the app and install with {who}"),
            None => println!("not signed (no --sign)"),
        }
        // The installer in the folder agrees with the folder, as `--from` will see it.
        let said = std::process::Command::new(folder.join("install"))
            .arg("--verify-payload")
            .arg(&folder)
            .output()
            .map_err(|e| format!("cannot run the sealed install: {e}"))?;
        if !said.status.success() {
            return Err(format!(
                "the sealed install does not accept its own release folder: {}",
                String::from_utf8_lossy(&said.stderr).trim()
            ));
        }
        // The Claude Desktop extension, zipped from the sealed folder's own
        // plugin/claude-desktop/ (see `vrelay_install::mcpb`).
        let mcpb = mcpb::write(&folder, &version, &a.out)?;
        let packaged = pack(
            &folder,
            &version,
            &a.out,
            std::path::Path::new("/usr/bin/tar"),
        )?;
        // What an updater will do first with this tarball: read it. A release
        // that the updater's own reader would refuse (an unsafe entry, a size
        // past its caps) is not published.
        let said = vitruvian_relay_connector::tarcheck::inspect_file(
            &packaged.tarball,
            &vitruvian_relay_connector::tarcheck::LIMITS,
            &vitruvian_relay_connector::update::folder_name(&version),
        )?;
        println!(
            "the updater's reader accepts the tarball ({} entries, {} bytes expanded)",
            said.entries, said.expanded_bytes
        );
        Ok((packaged, mcpb))
    })();
    let _ = std::fs::remove_dir_all(&stage);
    let (packaged, mcpb) = done?;
    println!("{}", packaged.tarball.display());
    println!("{}", packaged.checksum.display());
    if let Some(m) = mcpb {
        println!("{}", m.display());
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("vrelay package: {e}");
        std::process::exit(1);
    }
}
