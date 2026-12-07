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

//! Offline `local-changes.tsv` validation runner compiled by `upstream_tracking`.

use std::path::PathBuf;
use std::process;
use vitruvian_upstream_track::run_offline_test;

fn main() {
    let changes_file = match std::env::var("UPSTREAM_TRACK_CHANGES_RUNFILE") {
        Ok(p) if !p.is_empty() => PathBuf::from(p),
        _ => {
            eprintln!("UPSTREAM_TRACK_CHANGES_RUNFILE must be set");
            process::exit(2);
        }
    };
    let local_dir = std::env::var("UPSTREAM_TRACK_LOCAL_DIR").unwrap_or_default();
    let req_raw = std::env::var("UPSTREAM_TRACK_REQUIRED_PATHS").unwrap_or_default();
    let required: Vec<&str> = req_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    if let Err(e) = run_offline_test(&changes_file, &local_dir, &required) {
        eprintln!("upstream_test failed:\n{e}");
        process::exit(1);
    }
    println!("upstream_test ok: {}", changes_file.display());
}
