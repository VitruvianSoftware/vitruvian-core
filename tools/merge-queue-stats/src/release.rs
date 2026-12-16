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

//! `--releases`: how long a merged change takes to become installable.
//!
//! `--flow` ends when a pull request merges. This starts there. A change
//! that merges is not yet in anyone's hands: release-please opens a release
//! pull request, that goes through the merge queue, the release is published
//! and its files are built and attached. A tool in the Vitruvian Atrium
//! catalog then needs two more pull requests through the queue: one that
//! lists the new version in catalog/tools.json, and one that writes the
//! signed copy into the website. The website is then exported to the
//! repository it is served from.
//!
//! A release is followed by what GitHub recorded, never by a guess at what
//! a workflow meant to do:
//!
//! - its changes are the pull requests its release notes name;
//! - its release pull request is the merged one on release-please's branch
//!   for the component, whose title names the version;
//! - a catalog tool is installable once a signed-catalog pull request that
//!   merged after the release lists that version or a later one, and the
//!   website holding it has been exported. The catalog often skips a
//!   version: the next release lands before the first one's catalog pull
//!   request merges, and the change then ships in the later version. A
//!   release from before its tool was in the catalog is left out: a person
//!   lists a tool the first time, and that wait is not the pipeline's;
//! - anything else is installable once the last file is attached to its
//!   release, or, for a product that attaches no files, once the release is
//!   published.

use std::collections::{BTreeMap, HashMap};

use crate::flow::{secs, text, text2};
use crate::json::Value;
use crate::pytime;
use crate::stats::percentile;

/// The signed tool catalog the website serves: a byte copy of
/// catalog/tools.json.
pub const SITE_CATALOG: &str = "apps/web/vitruviansoftware-dev/tools/catalog/tools.json";

/// Which releases each catalog tool comes from.
pub const SOURCES: &str = "catalog/sources.json";

/// The workflow that pushes the website to the repository it is served from.
pub const EXPORT_WORKFLOW: &str = "copybara-export-site-vitruviansoftware-dev.yaml";

/// The branch catalog-publish opens its signed-catalog pull requests from.
pub const PUBLISH_BRANCH: &str = "auto/catalog-publish";

const RELEASE_BRANCH: &str = "release-please--branches--main--components--";

pub type Version = (u64, u64, u64);

/// `1.55.3`, and nothing looser: a beta or a two-part version is not a
/// release this report follows.
pub fn version(text: &str) -> Option<Version> {
    let mut parts = text.split('.');
    let mut next = || -> Option<u64> {
        let p = parts.next()?;
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse().ok()
    };
    let v = (next()?, next()?, next()?);
    parts.next().is_none().then_some(v)
}

fn dotted(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

/// A release tag as release-please writes it: `<component>-v<version>`.
pub fn tag(tag: &str) -> Option<(&str, Version)> {
    let (component, v) = tag.rsplit_once("-v")?;
    if component.is_empty() {
        return None;
    }
    Some((component, version(v)?))
}

/// The pull requests a release's notes name, one for each line of the notes.
/// A squash commit's subject ends with its own pull request's number, so the
/// last link on a line is the change; a number before it is one the subject
/// mentions (a revert names the pull request it reverts).
pub fn changes(notes: &str) -> Vec<u64> {
    let mut out: Vec<u64> = notes
        .lines()
        .filter(|l| l.starts_with("* "))
        .filter_map(last_link)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn last_link(line: &str) -> Option<u64> {
    line.match_indices("/issues/")
        .filter_map(|(i, m)| {
            let rest = &line[i + m.len()..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 || !rest[digits..].starts_with(')') {
                return None;
            }
            rest[..digits].parse().ok()
        })
        .last()
}

// -------------------------------------------------------------- parsing

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    pub component: String,
    pub version: Version,
    pub published: i64,
    /// The pull requests the release notes name.
    pub changes: Vec<u64>,
    /// Each file attached: its name, and when its upload finished.
    pub files: Vec<(String, i64)>,
}

/// One item of `GET /repos/{repo}/releases`. None for a draft, a
/// pre-release, and a tag that is not `<component>-v<version>`.
pub fn parse_release(v: &Value) -> Option<Release> {
    let flag = |key: &str| v.get(key).and_then(Value::as_bool) == Some(true);
    if flag("draft") || flag("prerelease") {
        return None;
    }
    let name = text(v, "tag_name");
    let (component, version) = tag(name)?;
    let files = match v.get("assets") {
        Some(Value::Arr(assets)) => assets
            .iter()
            .filter_map(|a| {
                let at = secs(text(a, "updated_at")).or_else(|| secs(text(a, "created_at")))?;
                Some((text(a, "name").to_string(), at))
            })
            .collect(),
        _ => Vec::new(),
    };
    Some(Release {
        tag: name.to_string(),
        component: component.to_string(),
        version,
        published: secs(text(v, "published_at"))?,
        changes: changes(text(v, "body")),
        files,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pull {
    pub number: u64,
    pub title: String,
    pub head_ref: String,
    pub created: i64,
    pub merged: Option<i64>,
    /// The commit the merge left on main; empty until it merges.
    pub merge_sha: String,
}

/// One item of `GET /repos/{repo}/pulls`, or one `GET .../pulls/{number}`.
pub fn parse_pull(v: &Value) -> Option<Pull> {
    Some(Pull {
        number: match v.get("number")? {
            Value::Int(n) => n.parse().ok()?,
            _ => return None,
        },
        title: text(v, "title").to_string(),
        head_ref: text2(v, "head", "ref").to_string(),
        created: secs(text(v, "created_at"))?,
        merged: secs(text(v, "merged_at")),
        merge_sha: text(v, "merge_commit_sha").to_string(),
    })
}

/// A tool in the catalog, and the releases it comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: String,
    pub component: String,
    /// The catalog's download on the release, `{version}` still to fill in.
    /// None when another repository builds it: its files are not on this
    /// repository's release.
    pub file: Option<String>,
}

/// catalog/sources.json. A tool released from `repo` is matched to a
/// component by its tag prefix; one released from a mirror repository, by
/// that repository's name, which is the component's.
pub fn parse_sources(v: &Value, repo: &str) -> Vec<Source> {
    let Some(Value::Arr(items)) = v.get("sources") else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|s| {
            let from = text(s, "repo");
            let (component, file) = if from.eq_ignore_ascii_case(repo) {
                (
                    text(s, "tagPrefix").strip_suffix("-v")?,
                    Some(text(s, "asset").to_string()),
                )
            } else {
                (from.rsplit('/').next()?, None)
            };
            let id = text(s, "id");
            (!id.is_empty() && !component.is_empty()).then(|| Source {
                id: id.to_string(),
                component: component.to_string(),
                file,
            })
        })
        .collect()
}

/// The version a catalog lists for each tool.
pub fn listed(catalog: &Value) -> HashMap<String, Version> {
    let Some(Value::Arr(tools)) = catalog.get("tools") else {
        return HashMap::new();
    };
    tools
        .iter()
        .filter_map(|t| Some((text(t, "id").to_string(), version(text(t, "version"))?)))
        .collect()
}

/// A run of the website export that succeeded.
#[derive(Clone, Debug, PartialEq)]
pub struct Export {
    pub sha: String,
    pub created: i64,
    pub done: i64,
}

/// One item of the export workflow's runs; None unless it succeeded.
pub fn parse_export(v: &Value) -> Option<Export> {
    if text(v, "conclusion") != "success" {
        return None;
    }
    Some(Export {
        sha: text(v, "head_sha").to_string(),
        created: secs(text(v, "created_at"))?,
        done: secs(text(v, "updated_at"))?,
    })
}

/// When the website holding a merged pull request reached the repository it
/// is served from: the first export to finish among the runs that carry the
/// merge. A run carries it when it names the merge's commit, or started at
/// the merge or after it: the queue can merge several pull requests in one
/// push, each push starts a run, and the run for the last commit can finish
/// before the run for this one.
pub fn exported(runs: &[Export], pull: &Pull) -> Option<i64> {
    let merged = pull.merged?;
    runs.iter()
        .filter(|r| r.sha == pull.merge_sha || r.created >= merged)
        .map(|r| r.done)
        .min()
}

// --------------------------------------------------------------- traces

/// How a catalog tool's release reached the catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    /// The version the catalog listed: this release's, or a later one that
    /// overtook it.
    pub version: Version,
    /// The catalog pull request for that version: opened, merged.
    pub bump: Option<(i64, i64)>,
    /// The signed-catalog pull request that carried it: number, merged.
    pub publish: (u64, i64),
    pub exported: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    /// Installed from the tool catalog. None until the catalog lists it.
    Catalog(Option<Listing>),
    /// Downloaded from the release: installable once its files are attached.
    Files,
    /// A product that attached no file to any release in the window: the
    /// release being published is all there is to wait for.
    Tag,
}

impl Route {
    pub const NAMES: [&'static str; 3] = ["tool catalog", "release files", "the release itself"];

    pub fn words(&self) -> &'static str {
        Route::NAMES[match self {
            Route::Catalog(_) => 0,
            Route::Files => 1,
            Route::Tag => 2,
        }]
    }
}

/// One release, from the changes in it to the moment it could be installed.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub release: Release,
    /// The release pull request: number, merged.
    pub release_pr: (u64, i64),
    /// The changes the notes name: pull request, merged.
    pub changes: Vec<(u64, i64)>,
    /// When the file users get was attached: the catalog's download for a
    /// catalog tool built here, the last file for any other release.
    pub file: Option<i64>,
    pub route: Route,
}

/// The steps a release takes, in order. Each is timed from the one before.
pub const STEPS: [&str; 7] = [
    "Release PR merged",
    "Release published",
    "Files attached",
    "Catalog PR opened",
    "Catalog PR merged",
    "Signed catalog merged",
    "Website exported",
];

impl Trace {
    pub fn installable(&self) -> Option<i64> {
        match &self.route {
            Route::Catalog(listing) => listing.as_ref()?.exported,
            Route::Files => self.file,
            Route::Tag => Some(self.release.published),
        }
    }

    /// Minutes each of `STEPS` took. The first is timed from the last change
    /// to merge. None for a step this release does not take, or has not
    /// finished.
    pub fn steps(&self) -> [Option<f64>; 7] {
        let mins = |from: Option<i64>, to: Option<i64>| Some((to? - from?) as f64 / 60.0);
        let last_change = self.changes.iter().map(|c| c.1).max();
        let merged = Some(self.release_pr.1);
        let published = Some(self.release.published);
        let listing = match &self.route {
            Route::Catalog(l) => l.as_ref(),
            _ => None,
        };
        let opened = listing.and_then(|l| l.bump).map(|b| b.0);
        let bumped = listing.and_then(|l| l.bump).map(|b| b.1);
        let signed = listing.map(|l| l.publish.1);
        [
            mins(last_change, merged),
            mins(merged, published),
            mins(published, self.file),
            mins(self.file.or(published), opened),
            mins(opened, bumped),
            mins(bumped, signed),
            mins(signed, listing.and_then(|l| l.exported)),
        ]
    }

    /// True when the catalog never listed this release as itself.
    pub fn overtaken(&self) -> bool {
        matches!(&self.route, Route::Catalog(Some(l)) if l.version > self.release.version)
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Built {
    pub traces: Vec<Trace>,
    /// Tags of releases with no merged release pull request.
    pub skipped: Vec<String>,
    /// Tags of releases of a catalog tool from before the catalog listed
    /// that tool.
    pub unlisted: Vec<String>,
    /// Changes named in release notes that are not pull requests merged
    /// before their release.
    pub unread: usize,
}

fn release_pull(pulls: &[Pull], r: &Release) -> Option<(u64, i64)> {
    let head = format!("{}{}", RELEASE_BRANCH, r.component);
    let title = format!("release {} {}", r.component, dotted(r.version));
    pulls
        .iter()
        .filter(|p| p.head_ref == head && p.title.ends_with(&title))
        .find_map(|p| Some((p.number, p.merged?)))
}

/// Follow each release. `site` reads the versions the website's catalog
/// lists at a commit; it is asked only for the commits of signed-catalog
/// pull requests, each at most as often as a release needs it.
pub fn traces<E>(
    releases: &[Release],
    pulls: &[Pull],
    sources: &[Source],
    exports: &[Export],
    site: &mut dyn FnMut(&str) -> Result<HashMap<String, Version>, E>,
) -> Result<Built, E> {
    let by_number: HashMap<u64, &Pull> = pulls.iter().map(|p| (p.number, p)).collect();
    let mut publishes: Vec<&Pull> = pulls
        .iter()
        .filter(|p| p.head_ref == PUBLISH_BRANCH)
        .collect();
    publishes.sort_by_key(|p| p.merged);
    let ships_files = |component: &str| {
        releases
            .iter()
            .any(|r| r.component == component && !r.files.is_empty())
    };

    let mut out = Built::default();
    for r in releases {
        let Some(release_pr) = release_pull(pulls, r) else {
            out.skipped.push(r.tag.clone());
            continue;
        };
        let mut changes = Vec::new();
        for n in &r.changes {
            match by_number.get(n).and_then(|p| p.merged) {
                Some(at) if at <= release_pr.1 => changes.push((*n, at)),
                _ => out.unread += 1,
            }
        }
        let (file, route) = match sources.iter().find(|s| s.component == r.component) {
            Some(s) => {
                let name = s
                    .file
                    .as_ref()
                    .map(|f| f.replace("{version}", &dotted(r.version)));
                let file = name
                    .and_then(|n| r.files.iter().find(|f| f.0 == n))
                    .map(|f| f.1);
                match listing(r, s, pulls, &publishes, exports, site)? {
                    Found::NotInCatalog => {
                        out.unlisted.push(r.tag.clone());
                        continue;
                    }
                    Found::Waiting => (file, Route::Catalog(None)),
                    Found::Listed(l) => (file, Route::Catalog(Some(l))),
                }
            }
            None if ships_files(&r.component) => (r.files.iter().map(|f| f.1).max(), Route::Files),
            None => (None, Route::Tag),
        };
        out.traces.push(Trace {
            release: r.clone(),
            release_pr,
            changes,
            file,
            route,
        });
    }
    Ok(out)
}

enum Found {
    Listed(Listing),
    /// No signed catalog since the release lists it yet.
    Waiting,
    /// The first signed catalog after the release does not hold the tool at
    /// all: the release is from before the tool was listed.
    NotInCatalog,
}

fn listing<E>(
    r: &Release,
    s: &Source,
    pulls: &[Pull],
    publishes: &[&Pull],
    exports: &[Export],
    site: &mut dyn FnMut(&str) -> Result<HashMap<String, Version>, E>,
) -> Result<Found, E> {
    let mut first = true;
    for p in publishes {
        let Some(merged) = p.merged.filter(|m| *m > r.published) else {
            continue;
        };
        let held = site(&p.merge_sha)?.get(&s.id).copied();
        if first && held.is_none() {
            return Ok(Found::NotInCatalog);
        }
        first = false;
        let Some(version) = held.filter(|v| *v >= r.version) else {
            continue;
        };
        let head = format!("catalog/bump-{}-{}", s.id, dotted(version));
        let bump = pulls
            .iter()
            .filter(|b| b.head_ref == head)
            .find_map(|b| Some((b.created, b.merged.filter(|m| *m <= merged)?)));
        return Ok(Found::Listed(Listing {
            version,
            bump,
            publish: (p.number, merged),
            exported: exported(exports, p),
        }));
    }
    Ok(Found::Waiting)
}

// --------------------------------------------------------------- report

pub struct Report<'a> {
    pub repo: &'a str,
    pub since: i64,
    pub until: i64,
    pub built: &'a Built,
}

/// A length of time for a reader: `47 min`, `2h 59m`, `3d 4h`.
pub fn span(minutes: f64) -> String {
    let m = minutes.round().max(0.0) as i64;
    if m < 60 {
        format!("{} min", m)
    } else if m < 48 * 60 {
        format!("{}h {:02}m", m / 60, m % 60)
    } else {
        format!("{}d {}h", m / 1440, m % 1440 / 60)
    }
}

fn spread(values: &[f64]) -> String {
    match (percentile(values, 0.5), percentile(values, 0.9)) {
        (Some(median), Some(p90)) => format!("median {}, p90 {}", span(median), span(p90)),
        _ => "\u{2013}".into(),
    }
}

fn count(n: usize, noun: &str) -> String {
    format!("{} {}{}", n, noun, if n == 1 { "" } else { "s" })
}

/// What one row of the report adds up: the releases of a product or a route.
struct Row<'a> {
    traces: Vec<&'a Trace>,
}

impl Row<'_> {
    fn changes(&self) -> usize {
        self.traces.iter().map(|t| t.changes.len()).sum()
    }

    fn waiting(&self) -> usize {
        self.traces
            .iter()
            .filter(|t| t.installable().is_none())
            .count()
    }

    /// Minutes from each change merging to its release being installable.
    fn per_change(&self) -> Vec<f64> {
        self.traces
            .iter()
            .filter_map(|t| Some((t, t.installable()?)))
            .flat_map(|(t, at)| t.changes.iter().map(move |c| (at - c.1) as f64 / 60.0))
            .collect()
    }

    /// Minutes from each release pull request merging to installable.
    fn per_release(&self) -> Vec<f64> {
        self.traces
            .iter()
            .filter_map(|t| Some((t.installable()? - t.release_pr.1) as f64 / 60.0))
            .collect()
    }

    fn step(&self, i: usize) -> String {
        let values: Vec<f64> = self.traces.iter().filter_map(|t| t.steps()[i]).collect();
        percentile(&values, 0.5).map_or("\u{2013}".into(), span)
    }

    fn times(&self) -> String {
        format!(
            "{} | {} | {} | {} | {}",
            self.traces.len(),
            self.changes(),
            spread(&self.per_change()),
            spread(&self.per_release()),
            self.waiting()
        )
    }

    fn steps(&self) -> String {
        (0..STEPS.len())
            .map(|i| self.step(i))
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

/// `report`: the Markdown `--releases` prints.
pub fn report(r: &Report) -> String {
    let stamp = |t: i64| pytime::format(t * 1_000_000, "%Y-%m-%d %H:%M");
    let traces = &r.built.traces;

    let mut by_product: BTreeMap<&str, Row> = BTreeMap::new();
    for t in traces {
        by_product
            .entry(&t.release.component)
            .or_insert(Row { traces: Vec::new() })
            .traces
            .push(t);
    }
    let mut products: Vec<(&str, Row)> = by_product.into_iter().collect();
    products.sort_by(|a, b| {
        (b.1.changes(), b.1.traces.len(), a.0).cmp(&(a.1.changes(), a.1.traces.len(), b.0))
    });
    let routes: Vec<(&str, Row, usize)> = Route::NAMES
        .iter()
        .map(|name| {
            let of = |t: &&Trace| t.route.words() == *name;
            let row = Row {
                traces: traces.iter().filter(of).collect(),
            };
            let made = products
                .iter()
                .filter(|p| p.1.traces.iter().any(of))
                .count();
            (*name, row, made)
        })
        .filter(|(_, row, _)| !row.traces.is_empty())
        .collect();

    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "# Merge to installable: {}, {} to {} UTC",
        r.repo,
        stamp(r.since),
        stamp(r.until)
    ));
    lines.push(String::new());
    lines.push(format!(
        "{} of {} published in this window, carrying {} named in the release notes.",
        count(traces.len(), "release"),
        count(products.len(), "product"),
        count(traces.iter().map(|t| t.changes.len()).sum(), "change")
    ));
    if !r.built.skipped.is_empty() {
        lines.push(format!(
            "Left out: {} with no release pull request (for example `{}`).",
            count(r.built.skipped.len(), "release"),
            r.built.skipped[0]
        ));
    }
    if !r.built.unlisted.is_empty() {
        lines.push(format!(
            "Left out: {} of a tool the catalog did not list yet (for example `{}`).",
            count(r.built.unlisted.len(), "release"),
            r.built.unlisted[0]
        ));
    }
    if r.built.unread > 0 {
        lines.push(format!(
            "Not counted: {} that the notes name but that did not merge before the release.",
            count(r.built.unread, "change")
        ));
    }

    lines.push(String::new());
    lines.push("## By route to the user".into());
    lines.push(String::new());
    lines.push(
        "| Route | Products | Releases | Changes | Change merged to installable | \
         Release PR merged to installable | Not installable yet |"
            .into(),
    );
    lines.push("|---|---|---|---|---|---|---|".into());
    for (name, row, made) in &routes {
        lines.push(format!("| {} | {} | {} |", name, made, row.times()));
    }

    lines.push(String::new());
    lines.push("## By product".into());
    lines.push(String::new());
    lines.push(
        "| Product | Route | Releases | Changes | Change merged to installable | \
         Release PR merged to installable | Not installable yet |"
            .into(),
    );
    lines.push("|---|---|---|---|---|---|---|".into());
    for (name, row) in &products {
        lines.push(format!(
            "| {} | {} | {} |",
            name,
            row.traces[0].route.words(),
            row.times()
        ));
    }

    lines.push(String::new());
    lines.push("## Where the time goes".into());
    lines.push(String::new());
    lines.push(
        "The median time each step took, measured from the step before it. The first is \
         measured from the last change to merge."
            .into(),
    );
    lines.push(String::new());
    lines.push(format!("| Releases of | {} |", STEPS.join(" | ")));
    lines.push(format!("|---|{}", "---|".repeat(STEPS.len())));
    for (name, row, _) in &routes {
        lines.push(format!("| all by {} | {} |", name, row.steps()));
    }
    for (name, row) in &products {
        lines.push(format!("| {} | {} |", name, row.steps()));
    }

    let catalog: Vec<&Trace> = traces
        .iter()
        .filter(|t| matches!(t.route, Route::Catalog(_)))
        .collect();
    let overtaken: Vec<&&Trace> = catalog.iter().filter(|t| t.overtaken()).collect();
    if !catalog.is_empty() {
        lines.push(String::new());
        lines.push("## Releases the catalog skipped".into());
        lines.push(String::new());
        let mut each: BTreeMap<&str, usize> = BTreeMap::new();
        for t in &overtaken {
            *each.entry(&t.release.component).or_default() += 1;
        }
        let named: Vec<String> = each.iter().map(|(k, n)| format!("{} {}", k, n)).collect();
        lines.push(format!(
            "{} of {} through the tool catalog never appeared in it: a later version was \
             listed first, and their changes shipped in that one{}",
            overtaken.len(),
            count(catalog.len(), "release"),
            if named.is_empty() {
                ".".to_string()
            } else {
                format!(" ({}).", named.join(", "))
            }
        ));
    }

    let mut slow: Vec<(f64, &Trace)> = traces
        .iter()
        .filter_map(|t| Some(((t.installable()? - t.release_pr.1) as f64 / 60.0, t)))
        .collect();
    slow.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then(a.1.release.tag.cmp(&b.1.release.tag))
    });
    if !slow.is_empty() {
        lines.push(String::new());
        lines.push("## Slowest releases".into());
        lines.push(String::new());
        lines.push(
            "| Release | Release PR merged (UTC) | Release PR merged to installable | \
             Longest step |"
                .into(),
        );
        lines.push("|---|---|---|---|".into());
        for (took, t) in slow.iter().take(5) {
            let longest = t
                .steps()
                .iter()
                .enumerate()
                .skip(1)
                .filter_map(|(i, s)| Some((s.as_ref()?, i)))
                .max_by(|a, b| a.0.total_cmp(b.0))
                .map_or("\u{2013}".to_string(), |(m, i)| {
                    format!("{}, {}", STEPS[i], span(*m))
                });
            lines.push(format!(
                "| {} | {} | {} | {} |",
                t.release.tag,
                stamp(t.release_pr.1),
                span(*took),
                longest
            ));
        }
    }

    let waiting: Vec<&str> = traces
        .iter()
        .filter(|t| t.installable().is_none())
        .map(|t| t.release.tag.as_str())
        .collect();
    if !waiting.is_empty() {
        lines.push(String::new());
        lines.push("## Not installable yet".into());
        lines.push(String::new());
        let shown: Vec<String> = waiting
            .iter()
            .take(10)
            .map(|t| format!("`{}`", t))
            .collect();
        lines.push(format!(
            "{}{}.",
            shown.join(", "),
            if waiting.len() > shown.len() {
                format!(" and {} more", waiting.len() - shown.len())
            } else {
                String::new()
            }
        ));
    }

    lines.push(String::new());
    lines.push("## How to read this".into());
    lines.push(String::new());
    for line in [
        "A change is a pull request the release notes name, so only the kinds of commit \
         that release-please lists (`feat`, `fix` and the like).",
        "Tool catalog: installable once a signed catalog that lists the version, or a later \
         one, has merged and the website holding it has been exported. The website's own \
         build and deploy follow in another repository and are not counted.",
        "Release files: installable once the last file is attached to the release. The \
         release itself: a product that attached no file to any release in this window, \
         installable once the release is published.",
        "After its own trip through the merge queue, a change released through the tool \
         catalog waits for three more pull requests to make theirs: the release, the \
         catalog entry and the signed catalog. One released as files waits for one.",
    ] {
        lines.push(format!("- {}", line));
    }
    lines.push(String::new());
    lines.join("\n")
}

#[cfg(test)]
#[path = "release_tests.rs"]
mod tests;
