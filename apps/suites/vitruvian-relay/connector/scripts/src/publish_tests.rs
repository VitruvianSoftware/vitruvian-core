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

//! `publish` against a fake `gh`: nothing is uploaded unless the tag and the
//! files are right, and the job fails when GitHub's answer lacks a file.

use crate::layout::test_dir;
use crate::mcpb::{mcpb_name, zip, Entry};
use crate::publish::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use vitruvian_relay_connector::update::{checksum_name, sha256_hex, tarball_name};
use vitruvian_relay_connector::version::Version;
use vitruvian_relay_connector::Result;

fn v() -> Version {
    Version::current()
}

fn out_dir(name: &str) -> (PathBuf, Vec<u8>) {
    let t = test_dir(name);
    let body = b"tarball bytes".to_vec();
    std::fs::write(t.join(tarball_name(&v())), &body).unwrap();
    std::fs::write(
        t.join(checksum_name(&v())),
        format!("{}  {}\n", sha256_hex(&body), tarball_name(&v())),
    )
    .unwrap();
    std::fs::write(t.join(mcpb_name(&v())), extension(&v().to_string())).unwrap();
    (t, body)
}

/// A `.mcpb` whose manifest says `version`.
fn extension(version: &str) -> Vec<u8> {
    let manifest = serde_json::json!({
        "manifest_version": "0.3", "name": "vitruvian-desktop-relay-mcp", "version": version,
        "description": "d", "author": {"name": "a"},
        "server": {"type": "binary", "entry_point": "server/launch.sh",
                   "mcp_config": {"command": "/bin/sh", "args": ["${__dirname}/server/launch.sh"]}},
    });
    zip(&[
        Entry {
            path: "manifest.json".into(),
            mode: 0o644,
            data: manifest.to_string().into_bytes(),
        },
        Entry {
            path: "server/launch.sh".into(),
            mode: 0o644,
            data: b"exec true\n".to_vec(),
        },
    ])
    .unwrap()
}

/// Records every call; `view` is what `release view` answers.
struct FakeGh {
    calls: RefCell<Vec<Vec<String>>>,
    view: Result<String>,
}

impl Gh for FakeGh {
    fn run(&self, args: &[String]) -> Result<String> {
        self.calls.borrow_mut().push(args.to_vec());
        match args.get(1).map(String::as_str) {
            Some("view") => self.view.clone(),
            _ => Ok(String::new()),
        }
    }
}

fn gh(view: Result<String>) -> FakeGh {
    FakeGh {
        calls: RefCell::new(vec![]),
        view,
    }
}

fn listing(dir: &Path, drop: Option<&str>, tar_size: Option<u64>) -> String {
    let mut s = String::new();
    for name in [tarball_name(&v()), checksum_name(&v()), mcpb_name(&v())] {
        if drop == Some(name.as_str()) {
            continue;
        }
        let size = if name == tarball_name(&v()) {
            tar_size.unwrap_or_else(|| std::fs::metadata(dir.join(&name)).unwrap().len())
        } else {
            std::fs::metadata(dir.join(&name)).unwrap().len()
        };
        s.push_str(&format!("{name}\t{size}\n"));
    }
    s.push_str("something-else.txt\t5\n");
    s
}

#[test]
fn uploads_all_three_files_then_asks_github_what_it_holds() {
    let (dir, _) = out_dir("publish-ok");
    let g = gh(Ok(listing(&dir, None, None)));
    let got = publish(&g, "o/r", &v().tag(), &dir, &v()).unwrap();
    assert!(got.contains(&tarball_name(&v())));
    let calls = g.calls.borrow();
    assert_eq!(calls.len(), 2);
    let up = &calls[0];
    assert_eq!(&up[..3], ["release", "upload", &v().tag()]);
    assert!(up[3].ends_with(&tarball_name(&v())) && up[4].ends_with(&checksum_name(&v())));
    assert!(up[5].ends_with(&mcpb_name(&v())), "{up:?}");
    assert!(up.ends_with(&["--repo".into(), "o/r".into(), "--clobber".into()]));
    assert_eq!(&calls[1][..3], ["release", "view", &v().tag()]);
}

#[test]
fn a_file_github_does_not_list_fails_the_job_naming_it() {
    for gone in [tarball_name(&v()), checksum_name(&v()), mcpb_name(&v())] {
        let (dir, _) = out_dir("publish-missing");
        let g = gh(Ok(listing(&dir, Some(&gone), None)));
        let err = publish(&g, "o/r", &v().tag(), &dir, &v()).unwrap_err();
        assert!(
            err.contains(&gone) && err.contains("does not hold"),
            "{err}"
        );
    }
}

#[test]
fn a_file_at_the_wrong_size_fails_the_job() {
    let (dir, _) = out_dir("publish-size");
    for bad in [0, 3] {
        let g = gh(Ok(listing(&dir, None, Some(bad))));
        let err = publish(&g, "o/r", &v().tag(), &dir, &v()).unwrap_err();
        assert!(err.contains(&tarball_name(&v())), "{err}");
    }
}

#[test]
fn a_tag_that_is_not_this_builds_uploads_nothing() {
    let (dir, _) = out_dir("publish-tag");
    for tag in [
        "vitruvian-relay-connector-v99.0.0",
        "vitruvian-speaker-v1.0.0",
        "v0.1.0",
        "",
    ] {
        let g = gh(Ok(String::new()));
        let err = publish(&g, "o/r", tag, &dir, &v()).unwrap_err();
        assert!(err.contains("not this build's"), "{tag}: {err}");
        assert!(g.calls.borrow().is_empty(), "{tag} uploaded");
    }
}

#[test]
fn a_missing_or_empty_file_uploads_nothing() {
    let (dir, _) = out_dir("publish-files");
    std::fs::remove_file(dir.join(checksum_name(&v()))).unwrap();
    let g = gh(Ok(String::new()));
    assert!(publish(&g, "o/r", &v().tag(), &dir, &v()).is_err());
    assert!(g.calls.borrow().is_empty());
    let (dir, _) = out_dir("publish-empty");
    std::fs::write(dir.join(tarball_name(&v())), "").unwrap();
    let err = publish(&g, "o/r", &v().tag(), &dir, &v()).unwrap_err();
    assert!(err.contains("empty"), "{err}");
    assert!(g.calls.borrow().is_empty());
}

#[test]
fn a_missing_or_wrong_extension_uploads_nothing() {
    let g = gh(Ok(String::new()));
    // Not there.
    let (dir, _) = out_dir("publish-no-mcpb");
    std::fs::remove_file(dir.join(mcpb_name(&v()))).unwrap();
    assert!(publish(&g, "o/r", &v().tag(), &dir, &v()).is_err());
    // Empty.
    let (dir, _) = out_dir("publish-empty-mcpb");
    std::fs::write(dir.join(mcpb_name(&v())), "").unwrap();
    assert!(publish(&g, "o/r", &v().tag(), &dir, &v())
        .unwrap_err()
        .contains("empty"));
    // Not a zip.
    let (dir, _) = out_dir("publish-junk-mcpb");
    std::fs::write(dir.join(mcpb_name(&v())), "not a zip").unwrap();
    assert!(publish(&g, "o/r", &v().tag(), &dir, &v())
        .unwrap_err()
        .contains("not a zip"));
    // A manifest for another version: release-please did not move it.
    let (dir, _) = out_dir("publish-old-mcpb");
    std::fs::write(dir.join(mcpb_name(&v())), extension("0.0.1")).unwrap();
    let err = publish(&g, "o/r", &v().tag(), &dir, &v()).unwrap_err();
    assert!(err.contains("not ") && err.contains("0.0.1"), "{err}");
    assert!(
        g.calls.borrow().is_empty(),
        "uploaded: {:?}",
        g.calls.borrow()
    );
}

#[test]
fn a_tarball_that_no_longer_matches_its_checksum_uploads_nothing() {
    let (dir, _) = out_dir("publish-sum");
    std::fs::write(dir.join(tarball_name(&v())), "changed after packaging").unwrap();
    let g = gh(Ok(String::new()));
    let err = publish(&g, "o/r", &v().tag(), &dir, &v()).unwrap_err();
    assert!(err.contains("does not match"), "{err}");
    assert!(g.calls.borrow().is_empty());
}

#[test]
fn a_failing_upload_is_the_jobs_failure() {
    struct Down;
    impl Gh for Down {
        fn run(&self, _: &[String]) -> Result<String> {
            Err("gh release upload failed: HTTP 502".into())
        }
    }
    let (dir, _) = out_dir("publish-down");
    let err = publish(&Down, "o/r", &v().tag(), &dir, &v()).unwrap_err();
    assert!(err.contains("502"), "{err}");
}

#[test]
fn missing_assets_reads_name_tab_size_lines() {
    let want = vec![
        ("a.tar.gz".to_string(), 10u64),
        ("a.tar.gz.sha256".to_string(), 99),
    ];
    assert!(missing_assets("a.tar.gz\t10\na.tar.gz.sha256\t99\n", &want).is_empty());
    assert_eq!(missing_assets("a.tar.gz\t10\n", &want).len(), 1);
    assert_eq!(missing_assets("", &want).len(), 2);
    // A name that only starts the same does not count.
    assert_eq!(
        missing_assets("a.tar.gz.old\t10\na.tar.gz.sha256\t99\n", &want).len(),
        1
    );
    assert_eq!(
        missing_assets("a.tar.gz\tten\na.tar.gz.sha256\t99\n", &want).len(),
        1
    );
}
