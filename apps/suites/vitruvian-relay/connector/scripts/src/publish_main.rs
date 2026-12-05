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

//! `bazel run //apps/suites/vitruvian-relay/connector/scripts:publish -- --tag <tag> --dir <dir>`
//! (see `vrelay_install::publish`). Needs `gh` and `GH_TOKEN`.

use std::path::PathBuf;

use vitruvian_relay_connector::version::Version;
use vitruvian_relay_connector::Result;
use vrelay_install::publish::{publish, SystemGh};

const USAGE: &str = "usage: bazel run //apps/suites/vitruvian-relay/connector/scripts:publish -- \\
                     --tag <vitruvian-relay-connector-vX.Y.Z> --dir <folder package wrote> \\
                     [--repo <owner/name>]";

fn run(args: &[String]) -> Result<()> {
    let (mut tag, mut dir, mut repo) = (None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--tag" => tag = Some(it.next().ok_or(USAGE)?.clone()),
            "--dir" => dir = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            "--repo" => repo = Some(it.next().ok_or(USAGE)?.clone()),
            _ => return Err(USAGE.into()),
        }
    }
    let tag = tag.ok_or(USAGE)?;
    let dir = dir.ok_or(USAGE)?;
    let dir = if dir.is_absolute() {
        dir
    } else {
        std::env::var_os("BUILD_WORKING_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(dir)
    };
    // GITHUB_REPOSITORY is set on a runner; elsewhere the repo is named.
    let repo = repo
        .or_else(|| std::env::var("GITHUB_REPOSITORY").ok())
        .unwrap_or_else(|| vitruvian_relay_connector::update::REPO.to_string());
    let listing = publish(&SystemGh, &repo, &tag, &dir, &Version::current())?;
    println!("{tag} holds:\n{}", listing.trim_end());
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("vrelay publish: {e}");
        std::process::exit(1);
    }
}
