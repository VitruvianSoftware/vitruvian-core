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

//! How workflows get git history. Reads the real workflows.
//!
//! 1. No actions/checkout step sets `filter:`. With a partial-clone filter its
//!    fetch brings no file contents, so its `git checkout` downloads them in a
//!    second request that actions/checkout never retries; a stalled connection
//!    there failed jobs after 5 minutes (license-check and conformance-check,
//!    2026-12-18/19). Check out shallow and add `./.github/actions/fetch-history`
//!    for history instead.
//! 2. A sparse checkout followed by fetch-history lists that action's folder,
//!    or the step cannot find its own action.yml when it runs.

use std::path::PathBuf;

const FETCH_HISTORY: &str = "./.github/actions/fetch-history";

/// Indentation of a line, in spaces.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Is this line the start of a step (`- ` item) whose `uses:` is actions/checkout?
fn checkout_step(lines: &[&str], i: usize) -> bool {
    let t = lines[i].trim_start();
    if !t.starts_with("- ") {
        return false;
    }
    step_lines(lines, i).iter().any(|l| {
        l.trim_start()
            .trim_start_matches("- ")
            .starts_with("uses: actions/checkout@")
    })
}

/// The lines of the step starting at `i` (a `- ` item), up to the next item at
/// the same indentation or anything shallower.
fn step_lines<'a>(lines: &[&'a str], i: usize) -> Vec<&'a str> {
    let dash = indent(lines[i]);
    let mut out = vec![lines[i]];
    for l in &lines[i + 1..] {
        if l.trim().is_empty() || l.trim_start().starts_with('#') {
            continue;
        }
        if indent(l) <= dash {
            break;
        }
        out.push(l);
    }
    out
}

/// Every problem in one workflow's text, as "line N: what".
fn problems(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut bad = Vec::new();
    for i in 0..lines.len() {
        if !checkout_step(&lines, i) {
            continue;
        }
        let step = step_lines(&lines, i);
        if step.iter().any(|l| l.trim_start().starts_with("filter:")) {
            bad.push(format!(
                "line {}: actions/checkout sets `filter:`; check out shallow and use {FETCH_HISTORY} for history",
                i + 1
            ));
        }
        let sparse = step
            .iter()
            .any(|l| l.trim_start().starts_with("sparse-checkout:"));
        // The next step at the same indentation.
        let dash = indent(lines[i]);
        let next = (i + 1..lines.len())
            .find(|&j| indent(lines[j]) == dash && lines[j].trim_start().starts_with("- "));
        let next_is_fetch_history = next.is_some_and(|j| {
            step_lines(&lines, j).iter().any(|l| {
                l.trim_start()
                    .trim_start_matches("- ")
                    .starts_with(&format!("uses: {FETCH_HISTORY}"))
            })
        });
        if sparse
            && next_is_fetch_history
            && !step
                .iter()
                .any(|l| l.trim() == FETCH_HISTORY.trim_start_matches("./"))
        {
            bad.push(format!(
                "line {}: sparse checkout before fetch-history must list .github/actions/fetch-history",
                i + 1
            ));
        }
    }
    bad
}

#[test]
fn no_checkout_uses_a_partial_clone_filter() {
    let files = std::env::var("WORKFLOW_FILES").expect("WORKFLOW_FILES");
    let mut checkouts = 0;
    let mut fetch_history = 0;
    let mut found = Vec::new();
    for f in files.split_whitespace() {
        let text = std::fs::read_to_string(PathBuf::from(f)).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        checkouts += (0..lines.len())
            .filter(|&i| checkout_step(&lines, i))
            .count();
        fetch_history += text.matches(&format!("uses: {FETCH_HISTORY}")).count();
        for p in problems(&text) {
            found.push(format!("{f} {p}"));
        }
    }
    // A scan that finds nothing to scan proves nothing.
    assert!(
        checkouts > 50,
        "only {checkouts} actions/checkout steps found; is the scan broken?"
    );
    assert!(
        fetch_history > 30,
        "only {fetch_history} fetch-history steps found; is the scan broken?"
    );
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn catches_a_filter_and_a_sparse_list_without_the_action() {
    let filtered = "\
jobs:
  a:
    steps:
      - uses: actions/checkout@abc # v7
        with:
          fetch-depth: 0
          filter: blob:none
      - run: true
";
    assert_eq!(problems(filtered).len(), 1, "{:?}", problems(filtered));

    let sparse_missing = "\
    steps:
      - uses: actions/checkout@abc # v7
        with:
          sparse-checkout: |
            .github/actions/build-ci-tool
      - uses: ./.github/actions/fetch-history
";
    assert_eq!(
        problems(sparse_missing).len(),
        1,
        "{:?}",
        problems(sparse_missing)
    );

    let good = "\
    steps:
      - uses: actions/checkout@abc # v7
        id: clone
        with:
          persist-credentials: false
          sparse-checkout: |
            .github/actions/build-ci-tool
            .github/actions/fetch-history
      # comment
      - uses: ./.github/actions/fetch-history
        id: checkout
      - name: x
        uses: actions/checkout@abc
        with:
          path: other
";
    assert!(problems(good).is_empty(), "{:?}", problems(good));
}
