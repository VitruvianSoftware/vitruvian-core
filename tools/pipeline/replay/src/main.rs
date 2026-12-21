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

//! `bazel run //tools/pipeline/replay -- --map <map.json> [--commits N]`

use std::process::Command;

use replay::overlap;

fn git(root: &str, args: &[&str]) -> Result<String, String> {
    let o = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).to_string());
    }
    Ok(String::from_utf8_lossy(&o.stdout).to_string())
}

const USAGE: &str = "usage: replay --map <map.json> [--commits N] [--tip REF] [--repo-root DIR]
       replay --per-file --map <map.json> [--commits N] [--tip REF] [--repo-root DIR]
       replay --overlap --map <map.json> [--commits N] [--queued 3,10,30,100] [--branches FILE] [--tip REF] [--repo-root DIR]
See tools/pipeline/replay/README.md";

fn main() {
    let mut map_path = String::new();
    let mut commits = 200usize;
    let mut root = std::env::var("BUILD_WORKSPACE_DIRECTORY").unwrap_or_else(|_| ".".into());
    let mut tip = "origin/main".to_string();
    let mut overlap = false;
    let mut per_file = false;
    let mut queued = vec![3, 10, 30, 100];
    let mut branches = String::new();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < a.len() {
        if a[i] == "--overlap" {
            overlap = true;
            i += 1;
            continue;
        }
        if a[i] == "--per-file" {
            per_file = true;
            i += 1;
            continue;
        }
        let v = a.get(i + 1).cloned().unwrap_or_default();
        match a[i].as_str() {
            "--map" => map_path = v,
            "--commits" => commits = v.parse().unwrap_or(200),
            "--repo-root" => root = v,
            "--tip" => tip = v,
            "--branches" => branches = v,
            "--queued" => {
                queued = overlap::parse_queued(&v).unwrap_or_else(|| {
                    eprintln!("--queued takes numbers of 2 or more, separated by commas: {v}");
                    std::process::exit(2)
                })
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            x => {
                eprintln!("unknown flag {x}");
                std::process::exit(2);
            }
        }
        i += 2;
    }
    if map_path.is_empty() {
        eprintln!("--map is required (fetch one: see README.md)");
        std::process::exit(2);
    }
    let want = match plan::peek_rdeps_map_commit(&map_path) {
        c if c.is_empty() => {
            eprintln!("cannot read a commit from {map_path}");
            std::process::exit(1);
        }
        c => c,
    };
    let map = match plan::load_rdeps_map(&map_path, &want) {
        Ok(Some(m)) => m,
        Ok(None) => {
            eprintln!("{map_path} does not exist");
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("cannot use {map_path}: {e}");
            std::process::exit(1);
        }
    };
    let short = &want[..10.min(want.len())];
    if overlap {
        return overlap_report(&root, &map, short, commits, &tip, &queued, &branches);
    }
    if per_file {
        return per_file_report(&root, &map, short, commits, &tip);
    }
    if map.unit_packages.is_none() {
        eprintln!("this map has no unit_packages, so old and new would be identical");
        std::process::exit(1);
    }
    let log = git(
        &root,
        &[
            "log",
            "--first-parent",
            "-n",
            &commits.to_string(),
            "--format=%H",
            &tip,
        ],
    )
    .unwrap_or_else(|e| {
        eprintln!("git log: {e}");
        std::process::exit(1)
    });
    let mut results = Vec::new();
    for c in log.lines() {
        let files = match git(&root, &["diff", "--name-only", &format!("{c}^"), c]) {
            Ok(o) => replay::parse_files(&o),
            Err(_) => continue,
        };
        results.push((
            c[..10.min(c.len())].to_string(),
            replay::replay_one(&root, &map, files),
        ));
    }
    print!("{}", replay::render(&replay::tally(&results)));
    println!("\nPlanned against the checkout at {root} and the map for {short}; package ownership of files added or moved since then is approximated.");
}

fn overlap_report(
    root: &str,
    map: &plan::RdepsMap,
    map_commit: &str,
    commits: usize,
    tip: &str,
    queued: &[usize],
    branches: &str,
) {
    let kinds = if branches.is_empty() {
        None
    } else {
        match std::fs::read_to_string(branches) {
            Ok(t) => Some(overlap::parse_branches(&t)),
            Err(e) => {
                eprintln!("cannot read {branches}: {e}");
                std::process::exit(1);
            }
        }
    };
    // Hash, the day it merged, subject.
    let log = git(
        root,
        &[
            "log",
            "--first-parent",
            "-n",
            &commits.to_string(),
            "--format=%H%x09%cs%x09%s",
            tip,
        ],
    )
    .unwrap_or_else(|e| {
        eprintln!("git log: {e}");
        std::process::exit(1)
    });
    let mut changes = Vec::new();
    let mut days = Vec::new();
    for line in log.lines() {
        let mut part = line.splitn(3, '\t');
        let (Some(c), Some(day), Some(subject)) = (part.next(), part.next(), part.next()) else {
            continue;
        };
        // The oldest commit of a shallow clone has no parent to compare with.
        let Ok(out) = git(root, &["diff", "--name-only", &format!("{c}^"), c]) else {
            continue;
        };
        let files = replay::parse_files(&out);
        changes.push(overlap::Change {
            id: c[..10.min(c.len())].to_string(),
            subject: subject.to_string(),
            reach: overlap::reach(root, map, &files),
            files,
        });
        days.push(day.to_string());
    }
    if changes.is_empty() {
        eprintln!("no commit to read at {tip}");
        std::process::exit(1);
    }
    changes.reverse();
    print!(
        "{}",
        overlap::report(&overlap::Input {
            changes: &changes,
            kinds: kinds.as_ref(),
            queued,
            from: &days[days.len() - 1],
            to: &days[0],
            map_commit,
        })
    );
    println!("\nPlanned against the checkout at {root}; package ownership of files added or moved since each merge is approximated.");
}

/// `--per-file`: every unit each commit wakes with the map as it is and with
/// its per-file fields removed.
fn per_file_report(root: &str, map: &plan::RdepsMap, map_commit: &str, commits: usize, tip: &str) {
    if map.files.is_none() || map.unit_files.is_none() {
        eprintln!("this map has no files or unit_files, so both plans would be the same; build one with --emit-rdeps-map");
        std::process::exit(1);
    }
    let mac: std::collections::BTreeSet<String> = plan::Engine::new(root, &replay::NoLiveQuery)
        .discover_units()
        .unwrap_or_else(|e| {
            eprintln!("discover units: {e}");
            std::process::exit(1)
        })
        .into_iter()
        .filter(|u| plan::is_mac_runner(&u.runner))
        .map(|u| u.name)
        .collect();
    let old = replay::per_file::without_per_file(map, &mac);
    let log = git(
        root,
        &[
            "log",
            "--first-parent",
            "-n",
            &commits.to_string(),
            "--format=%H",
            tip,
        ],
    )
    .unwrap_or_else(|e| {
        eprintln!("git log: {e}");
        std::process::exit(1)
    });
    let mut results = Vec::new();
    for c in log.lines() {
        let files = match git(root, &["diff", "--name-only", &format!("{c}^"), c]) {
            Ok(o) => replay::parse_files(&o),
            Err(_) => continue,
        };
        results.push((
            c[..10.min(c.len())].to_string(),
            replay::per_file::replay_one(root, map, &old, files),
        ));
    }
    print!(
        "{}",
        replay::per_file::render(&replay::per_file::tally(&results, &mac))
    );
    println!("\nPlanned against the checkout at {root} and the map for {map_commit}; package ownership of files added or moved since then is approximated.");
}
