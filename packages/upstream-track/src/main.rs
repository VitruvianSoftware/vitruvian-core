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

//! Generic CLI entrypoint compiled by the `upstream_tracking` Bazel macro.
//!
//! Under Bazel the settings are compiled in (`rustc_env`, read with
//! `option_env!`). Built with plain rustc (packages/upstream-track/run-target.sh)
//! there are none, so `--from-build //pkg:target` reads them from the BUILD file.

use std::process;
use vitruvian_upstream_track::build_config::{config_from_build, config_from_env};
use vitruvian_upstream_track::{repo_root, run_cli, Config};

/// The settings defs.bzl compiled into this binary; each is None when it was
/// built without them.
fn compiled(key: &str) -> Option<String> {
    let v = match key {
        "UPSTREAM_TRACK_NAME" => option_env!("UPSTREAM_TRACK_NAME"),
        "UPSTREAM_TRACK_URL" => option_env!("UPSTREAM_TRACK_URL"),
        "UPSTREAM_TRACK_BRANCH" => option_env!("UPSTREAM_TRACK_BRANCH"),
        "UPSTREAM_TRACK_LOCAL_DIR" => option_env!("UPSTREAM_TRACK_LOCAL_DIR"),
        "UPSTREAM_TRACK_CHANGES_FILE" => option_env!("UPSTREAM_TRACK_CHANGES_FILE"),
        "UPSTREAM_TRACK_SYNC_DOC" => option_env!("UPSTREAM_TRACK_SYNC_DOC"),
        "UPSTREAM_TRACK_BAZEL_TARGET" => option_env!("UPSTREAM_TRACK_BAZEL_TARGET"),
        "UPSTREAM_TRACK_CACHE_SLUG" => option_env!("UPSTREAM_TRACK_CACHE_SLUG"),
        "UPSTREAM_TRACK_STRIP_MIT_HEADER" => option_env!("UPSTREAM_TRACK_STRIP_MIT_HEADER"),
        "UPSTREAM_TRACK_WATCH_HINTS" => option_env!("UPSTREAM_TRACK_WATCH_HINTS"),
        _ => None,
    };
    v.map(String::from)
}

/// `--from-build <label>` at the front of `args`: the settings read from that
/// label's BUILD file under the repo root (`--root` if given), with the two
/// arguments removed. Otherwise the compiled-in settings.
fn config(args: &mut Vec<String>) -> Result<Config, String> {
    if args.first().map(String::as_str) != Some("--from-build") {
        return Ok(config_from_env(compiled));
    }
    let target = args
        .get(1)
        .cloned()
        .ok_or("--from-build needs a label such as //pkg:track_upstream")?;
    args.drain(..2);
    let root_arg = args
        .iter()
        .position(|a| a == "--root")
        .and_then(|i| args.get(i + 1))
        .map(String::as_str);
    let root = repo_root(root_arg).map_err(|e| e.to_string())?;
    config_from_build(&root, &target)
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = match config(&mut args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("upstream: {e}");
            process::exit(2);
        }
    };
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    process::exit(run_cli(cfg, &refs));
}
