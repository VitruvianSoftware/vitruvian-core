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

//! The connector's version, and what a release tag may look like.
//!
//! release-please rewrites [`VERSION`] (the line that ends in its marker
//! comment) in each release PR. It lives here and not in `Cargo.toml`:
//! changing a workspace member's Cargo version would make the crate lock stale.

use std::cmp::Ordering;
use std::fmt;

use crate::Result;

/// This build's version. Do not edit by hand: release-please does.
pub const VERSION: &str = "0.1.12"; // x-release-please-version

/// The release-please component, and so the prefix of every release tag.
pub const COMPONENT: &str = "vitruvian-relay-connector";
/// A release tag is this, then the version: `vitruvian-relay-connector-v0.1.0`.
pub const TAG_PREFIX: &str = "vitruvian-relay-connector-v";

/// `MAJOR.MINOR.PATCH`, numbers only: no pre-release or build part, no
/// leading zeros. Anything else is not a version this connector installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    pub fn parse(s: &str) -> Result<Version> {
        let bad = || format!("{s:?} is not a version: expected MAJOR.MINOR.PATCH, numbers only");
        let mut parts = s.split('.');
        let mut next = || -> Result<u64> {
            let p = parts.next().ok_or_else(bad)?;
            let plain = !p.is_empty()
                && p.len() <= 9
                && p.bytes().all(|b| b.is_ascii_digit())
                && (p == "0" || !p.starts_with('0'));
            if !plain {
                return Err(bad());
            }
            p.parse().map_err(|_| bad())
        };
        let v = Version {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        if parts.next().is_some() {
            return Err(bad());
        }
        Ok(v)
    }

    /// The version of this build.
    pub fn current() -> Version {
        Version::parse(VERSION).expect("VERSION is MAJOR.MINOR.PATCH (a test checks it)")
    }

    /// `vitruvian-relay-connector-v<this>`.
    pub fn tag(&self) -> String {
        format!("{TAG_PREFIX}{self}")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch))
    }
}

/// The version in a release tag. The tag must be exactly
/// `vitruvian-relay-connector-v` and a plain `MAJOR.MINOR.PATCH`: a tag of
/// another product, `-rc.1`, `+build`, `v1.2` and the like are refused.
pub fn parse_tag(tag: &str) -> Result<Version> {
    let v = tag.strip_prefix(TAG_PREFIX).ok_or_else(|| {
        format!("the tag {tag:?} is not a vrelay release tag (it must start {TAG_PREFIX})")
    })?;
    Version::parse(v).map_err(|e| format!("the tag {tag:?} is not a release tag: {e}"))
}

/// What `vrelay version` prints.
pub fn banner() -> String {
    format!("vrelay {VERSION}")
}

/// The version in a [`banner`] (what `vrelay version` printed).
pub fn parse_banner(out: &str) -> Result<Version> {
    let v = out
        .trim()
        .strip_prefix("vrelay ")
        .ok_or_else(|| format!("{:?} is not what `vrelay version` prints", out.trim()))?;
    Version::parse(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_in_the_source_parses() {
        assert_eq!(Version::current().to_string(), VERSION);
    }

    #[test]
    fn the_release_marker_is_on_the_version_line() {
        // release-please's generic updater changes the line holding the marker;
        // this keeps both on one line.
        let src = include_str!("version.rs");
        let line = src
            .lines()
            .find(|l| l.starts_with("pub const VERSION"))
            .unwrap();
        assert!(line.ends_with("// x-release-please-version"), "{line}");
    }

    #[test]
    fn parses_plain_versions() {
        assert_eq!(
            Version::parse("1.22.333").unwrap(),
            Version {
                major: 1,
                minor: 22,
                patch: 333
            }
        );
        assert_eq!(Version::parse("0.0.0").unwrap().to_string(), "0.0.0");
    }

    #[test]
    fn refuses_what_is_not_major_minor_patch() {
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.3-rc.1",
            "1.2.3+b",
            "01.2.3",
            "1.02.3",
            "1.2.-3",
            " 1.2.3",
            "1.2.3 ",
            "v1.2.3",
            "1..3",
            "99999999999.0.0",
        ] {
            assert!(Version::parse(bad).is_err(), "{bad:?} parsed");
        }
    }

    #[test]
    fn compares_by_number_not_by_text() {
        let v = |s: &str| Version::parse(s).unwrap();
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("0.1.10") > v("0.1.9"));
        assert!(v("0.1.0") == v("0.1.0"));
        assert!(v("0.1.0") < v("0.1.1"));
        let mut all = vec![v("0.2.0"), v("0.10.0"), v("0.9.0")];
        all.sort();
        assert_eq!(all, [v("0.2.0"), v("0.9.0"), v("0.10.0")]);
    }

    #[test]
    fn tags_must_be_this_products_and_plain_semver() {
        assert_eq!(
            parse_tag("vitruvian-relay-connector-v0.1.7").unwrap(),
            Version::parse("0.1.7").unwrap()
        );
        assert_eq!(
            Version::parse("0.1.7").unwrap().tag(),
            "vitruvian-relay-connector-v0.1.7"
        );
        for bad in [
            "vitruvian-relay-connector-v",
            "vitruvian-relay-connector-vnext",
            "vitruvian-relay-connector-v1.2",
            "vitruvian-relay-connector-v1.2.3-rc.1",
            "vitruvian-relay-connector-v1.2.3+7",
            "vitruvian-relay-connector-v01.2.3",
            "vitruvian-relay-connector-1.2.3",
            "vitruvian-speaker-v1.2.3",
            "v1.2.3",
            "../vitruvian-relay-connector-v1.2.3",
            "vitruvian-relay-connector-v1.2.3/../../x",
        ] {
            assert!(parse_tag(bad).is_err(), "{bad:?} parsed");
        }
    }

    #[test]
    fn the_banner_round_trips() {
        assert_eq!(banner(), format!("vrelay {VERSION}"));
        assert_eq!(
            parse_banner(&format!("{}\n", banner())).unwrap(),
            Version::current()
        );
        assert!(parse_banner("0.1.0").is_err());
        assert!(parse_banner("vrelay 0.1").is_err());
        assert!(parse_banner("").is_err());
    }
}
