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

use std::process;
use vitruvian_upstream_track::{run_cli, Config};

fn main() {
    let cfg = Config {
        upstream_name: option_env!("UPSTREAM_TRACK_NAME")
            .unwrap_or("upstream")
            .to_string(),
        upstream_url: option_env!("UPSTREAM_TRACK_URL").unwrap_or("").to_string(),
        upstream_branch: option_env!("UPSTREAM_TRACK_BRANCH")
            .unwrap_or("main")
            .to_string(),
        local_dir: option_env!("UPSTREAM_TRACK_LOCAL_DIR")
            .unwrap_or("")
            .to_string(),
        changes_file: option_env!("UPSTREAM_TRACK_CHANGES_FILE")
            .unwrap_or("local-changes.tsv")
            .to_string(),
        sync_doc: option_env!("UPSTREAM_TRACK_SYNC_DOC")
            .unwrap_or("SYNC.md")
            .to_string(),
        bazel_target: option_env!("UPSTREAM_TRACK_BAZEL_TARGET")
            .unwrap_or(":track_upstream")
            .to_string(),
        cache_slug: option_env!("UPSTREAM_TRACK_CACHE_SLUG")
            .unwrap_or("default")
            .to_string(),
        strip_mit_header: option_env!("UPSTREAM_TRACK_STRIP_MIT_HEADER") == Some("1"),
        watch_hints: Config::parse_watch_hints(
            option_env!("UPSTREAM_TRACK_WATCH_HINTS").unwrap_or(""),
        ),
    };

    let args: Vec<String> = std::env::args().skip(1).collect();
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    process::exit(run_cli(cfg, &refs));
}
