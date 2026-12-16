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

//! The shapes are real ones from this repository on 16 December 2026. The
//! release followed most often is Vitruvian Speaker 1.55.3: its change was
//! pull request 6666, its release pull request 6671, its catalog pull
//! request 6675 and the signed catalog that carried it 6683.

use super::*;
use crate::json::loads;

const REPO: &str = "VitruvianSoftware/vitruvian-core";
const SPEAKER: &str = "dev.vitruvian.speaker";

fn t(clock: &str) -> i64 {
    secs(&format!("2026-12-16T{}Z", clock)).unwrap()
}

fn pull(number: u64, title: &str, head: &str, opened: &str, merged: Option<&str>) -> Pull {
    Pull {
        number,
        title: title.into(),
        head_ref: head.into(),
        created: t(opened),
        merged: merged.map(t),
        merge_sha: merged.map_or(String::new(), |_| format!("sha{}", number)),
    }
}

fn change(number: u64, merged: &str) -> Pull {
    pull(
        number,
        "fix: something",
        "fix/something",
        "00:30:00",
        Some(merged),
    )
}

fn release_pr(number: u64, component: &str, v: &str, merged: &str) -> Pull {
    pull(
        number,
        &format!("chore(main): release {} {}", component, v),
        &format!("release-please--branches--main--components--{}", component),
        "00:40:00",
        Some(merged),
    )
}

fn bump(number: u64, id: &str, v: &str, opened: &str, merged: Option<&str>) -> Pull {
    pull(
        number,
        &format!("feat(catalog): {} {}", id, v),
        &format!("catalog/bump-{}-{}", id, v),
        opened,
        merged,
    )
}

fn publish(number: u64, opened: &str, merged: &str) -> Pull {
    pull(
        number,
        "chore(site): publish the signed tool catalog",
        PUBLISH_BRANCH,
        opened,
        Some(merged),
    )
}

fn release(component: &str, v: &str, published: &str, changes: &[u64]) -> Release {
    Release {
        tag: format!("{}-v{}", component, v),
        component: component.into(),
        version: version(v).unwrap(),
        published: t(published),
        changes: changes.to_vec(),
        files: Vec::new(),
    }
}

fn with_files(mut r: Release, files: &[(&str, &str)]) -> Release {
    r.files = files.iter().map(|(n, at)| (n.to_string(), t(at))).collect();
    r
}

fn export(sha: &str, created: &str, done: &str) -> Export {
    Export {
        sha: sha.into(),
        created: t(created),
        done: t(done),
    }
}

fn speaker_source() -> Source {
    Source {
        id: SPEAKER.into(),
        component: "vitruvian-speaker".into(),
        file: Some("VitruvianSpeaker-{version}-tool.zip".into()),
    }
}

type Listed = Result<HashMap<String, Version>, String>;

/// The website's catalog at each signed-catalog commit: `(commit, tool,
/// version)`. A commit with no row for a tool does not list it.
fn site_of(rows: &[(&str, &str, &str)]) -> impl FnMut(&str) -> Listed {
    let rows: Vec<(String, String, Version)> = rows
        .iter()
        .map(|(sha, id, v)| (sha.to_string(), id.to_string(), version(v).unwrap()))
        .collect();
    move |sha: &str| {
        Ok(rows
            .iter()
            .filter(|r| r.0 == sha)
            .map(|r| (r.1.clone(), r.2))
            .collect())
    }
}

fn build(
    releases: &[Release],
    pulls: &[Pull],
    sources: &[Source],
    exports: &[Export],
    site: &[(&str, &str, &str)],
) -> Built {
    traces(releases, pulls, sources, exports, &mut site_of(site)).unwrap()
}

/// Speaker 1.55.3, every step as GitHub recorded it.
fn speaker() -> (Vec<Release>, Vec<Pull>, Vec<Export>) {
    let r = with_files(
        release("vitruvian-speaker", "1.55.3", "08:25:45", &[6666]),
        &[
            ("VitruvianSpeaker-1.55.3-arm64.dmg", "08:32:43"),
            ("VitruvianSpeaker-1.55.3-tool.zip", "08:32:55"),
            ("VitruvianSpeaker-1.55.3.dmg.sha256", "08:33:10"),
        ],
    );
    let pulls = vec![
        change(6666, "07:51:52"),
        release_pr(6671, "vitruvian-speaker", "1.55.3", "08:24:33"),
        bump(6675, SPEAKER, "1.55.3", "08:34:27", Some("09:47:08")),
        publish(6683, "09:47:53", "10:43:40"),
    ];
    let exports = vec![export("sha6683", "10:43:42", "10:50:38")];
    (vec![r], pulls, exports)
}

fn speaker_built() -> Built {
    let (releases, pulls, exports) = speaker();
    build(
        &releases,
        &pulls,
        &[speaker_source()],
        &exports,
        &[("sha6683", SPEAKER, "1.55.3")],
    )
}

fn table<'a>(out: &'a str, heading: &str) -> Vec<&'a str> {
    out.lines()
        .skip_while(|l| *l != heading)
        .skip(1)
        .skip_while(|l| !l.starts_with('|'))
        .skip(2)
        .take_while(|l| l.starts_with('|'))
        .collect()
}

// ------------------------------------------------------- names and notes

#[test]
fn a_version_is_three_numbers_and_nothing_else() {
    assert_eq!(version("1.55.3"), Some((1, 55, 3)));
    assert_eq!(version("0.1.87"), Some((0, 1, 87)));
    for loose in [
        "1.55",
        "1.55.3.1",
        "1.55.3-beta.b0cc335",
        "1..3",
        "",
        "v1.2.3",
        "1.2.x",
    ] {
        assert_eq!(version(loose), None, "{}", loose);
    }
}

#[test]
fn versions_order_by_number_not_by_text() {
    assert!(version("0.1.10") > version("0.1.9"));
    assert!(version("1.0.0") > version("0.99.99"));
}

#[test]
fn a_tag_gives_its_component_and_version() {
    assert_eq!(
        tag("vitruvian-speaker-v1.55.3"),
        Some(("vitruvian-speaker", (1, 55, 3)))
    );
    assert_eq!(
        tag("vitruvian-pagerduty-mcp-v0.1.9"),
        Some(("vitruvian-pagerduty-mcp", (0, 1, 9)))
    );
    // The name older Macs look for Atrium's releases under.
    assert_eq!(tag("vitruvian-v3.114.0"), Some(("vitruvian", (3, 114, 0))));
    for other in [
        "vitruvian-atrium-beta-latest",
        "v1.2.3",
        "-v1.2.3",
        "tinkerglass-v0.3",
    ] {
        assert_eq!(tag(other), None, "{}", other);
    }
}

/// The notes of release pull request 6671, and a revert as release-please
/// writes one: the reverted pull request's number comes first on the line.
#[test]
fn the_change_is_the_last_pull_request_on_each_line() {
    let notes = "## [1.55.3](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-speaker-v1.55.2...vitruvian-speaker-v1.55.3) (2026-12-16)\n\n\n### Bug Fixes\n\n* **vitruvian-speaker:** count a spoken comparison sign as said in the listen-back check ([#6666](https://github.com/VitruvianSoftware/vitruvian-core/issues/6666)) ([7a8ebf0](https://github.com/VitruvianSoftware/vitruvian-core/commit/7a8ebf04456e9636f927351ee03defb7247325c1))\n\n### Reverts\n\n* \"feat: hear it back ([#6100](https://github.com/VitruvianSoftware/vitruvian-core/issues/6100))\" ([#6650](https://github.com/VitruvianSoftware/vitruvian-core/issues/6650)) ([abc1234](https://github.com/VitruvianSoftware/vitruvian-core/commit/abc1234))\n";
    assert_eq!(changes(notes), vec![6650, 6666]);
}

#[test]
fn notes_give_each_change_once_and_only_from_their_list() {
    let line = "* a ([#12](https://github.com/o/r/issues/12)) ([aaaaaaa](https://github.com/o/r/commit/aaaaaaa))";
    let notes = format!(
        "See https://github.com/o/r/issues/99) for why.\n{}\n{}\n* no link here\n* half a link https://github.com/o/r/issues/7 and https://github.com/o/r/issues/)\n",
        line, line
    );
    assert_eq!(changes(&notes), vec![12]);
    assert_eq!(changes(""), Vec::<u64>::new());
}

// -------------------------------------------------------------- parsing

#[test]
fn a_release_is_read_with_its_changes_and_files() {
    let v = loads(
        r####"{"tag_name":"vitruvian-speaker-v1.55.3","draft":false,"prerelease":false,
            "created_at":"2026-12-16T07:57:27Z","published_at":"2026-12-16T08:25:45Z",
            "body":"### Bug Fixes\n\n* **vitruvian-speaker:** count ([#6666](https://github.com/VitruvianSoftware/vitruvian-core/issues/6666)) ([7a8ebf0](https://github.com/VitruvianSoftware/vitruvian-core/commit/7a8ebf0))",
            "assets":[
              {"name":"VitruvianSpeaker-1.55.3-tool.zip","created_at":"2026-12-16T08:32:53Z","updated_at":"2026-12-16T08:32:55Z"},
              {"name":"VitruvianSpeaker-1.55.3-tool.zip.sha256","created_at":"2026-12-16T08:33:03Z"}]}"####,
    )
    .unwrap();
    let r = parse_release(&v).unwrap();
    assert_eq!(r.tag, "vitruvian-speaker-v1.55.3");
    assert_eq!(r.component, "vitruvian-speaker");
    assert_eq!(r.version, (1, 55, 3));
    // When it was published, not the date of the commit it tags.
    assert_eq!(r.published, t("08:25:45"));
    assert_eq!(r.changes, vec![6666]);
    // A file counts from the end of its upload; from its start when GitHub
    // gives no end.
    assert_eq!(
        r.files,
        vec![
            (
                "VitruvianSpeaker-1.55.3-tool.zip".to_string(),
                t("08:32:55")
            ),
            (
                "VitruvianSpeaker-1.55.3-tool.zip.sha256".to_string(),
                t("08:33:03")
            ),
        ]
    );
}

#[test]
fn drafts_betas_and_other_tags_are_not_releases() {
    let read = |tag: &str, extra: &str| {
        parse_release(
            &loads(&format!(
                r#"{{"tag_name":"{}","published_at":"2026-12-16T08:25:45Z"{}}}"#,
                tag, extra
            ))
            .unwrap(),
        )
    };
    assert!(read("tinkerglass-v0.3.3", "").is_some());
    assert!(read("tinkerglass-v0.3.3", r#","draft":true"#).is_none());
    assert!(read("tinkerglass-v0.3.3", r#","prerelease":true"#).is_none());
    assert!(read("tinkerglass-beta-latest", "").is_none());
    // Not published: nothing to time.
    assert!(parse_release(&loads(r#"{"tag_name":"tinkerglass-v0.3.3"}"#).unwrap()).is_none());
}

#[test]
fn a_pull_request_is_read_from_the_list() {
    let v = loads(
        r#"{"number":6675,"title":"feat(catalog): Vitruvian Speaker 1.55.3",
            "head":{"ref":"catalog/bump-dev.vitruvian.speaker-1.55.3"},
            "created_at":"2026-12-16T08:34:27Z","merged_at":"2026-12-16T09:47:08Z",
            "merge_commit_sha":"b884167bed508adcc09336267006f2b7dc2f671f"}"#,
    )
    .unwrap();
    assert_eq!(
        parse_pull(&v),
        Some(Pull {
            number: 6675,
            title: "feat(catalog): Vitruvian Speaker 1.55.3".into(),
            head_ref: "catalog/bump-dev.vitruvian.speaker-1.55.3".into(),
            created: t("08:34:27"),
            merged: Some(t("09:47:08")),
            merge_sha: "b884167bed508adcc09336267006f2b7dc2f671f".into(),
        })
    );
    let open =
        loads(r#"{"number":1,"created_at":"2026-12-16T08:34:27Z","merged_at":null}"#).unwrap();
    assert_eq!(parse_pull(&open).unwrap().merged, None);
}

/// Two rows of catalog/sources.json: a tool released here, and one a mirror
/// repository builds.
#[test]
fn a_catalog_tool_is_matched_to_its_component() {
    let v = loads(
        r#"{"sources":[
            {"id":"dev.vitruvian.speaker","repo":"VitruvianSoftware/vitruvian-core",
             "tagPrefix":"vitruvian-speaker-v","asset":"VitruvianSpeaker-{version}-tool.zip"},
            {"id":"dev.vitruvian.code","repo":"VitruvianSoftware/vitruvian-code",
             "tagPrefix":"v","asset":"vitruvian-code-tool-{version}.zip"},
            {"id":"","repo":"VitruvianSoftware/vitruvian-core","tagPrefix":"x-v","asset":"x"},
            {"id":"dev.odd","repo":"VitruvianSoftware/vitruvian-core","tagPrefix":"odd","asset":"x"}],
           "manual":{"dev.vitruvian.reference":"by hand"}}"#,
    )
    .unwrap();
    assert_eq!(
        parse_sources(&v, "vitruviansoftware/vitruvian-core"),
        vec![
            speaker_source(),
            Source {
                id: "dev.vitruvian.code".into(),
                component: "vitruvian-code".into(),
                file: None,
            },
        ]
    );
    assert_eq!(parse_sources(&loads("{}").unwrap(), REPO), Vec::new());
}

#[test]
fn a_catalog_gives_the_version_of_each_tool() {
    let v = loads(
        r#"{"version":1,"generated":"2026-12-16T12:28:42Z","tools":[
            {"id":"dev.vitruvian.speaker","version":"1.55.3"},
            {"id":"dev.vitruvian.remote","version":"0.1.87"},
            {"id":"dev.vitruvian.odd","version":"next"}]}"#,
    )
    .unwrap();
    let got = listed(&v);
    assert_eq!(got.len(), 2);
    assert_eq!(got[SPEAKER], (1, 55, 3));
    assert_eq!(got["dev.vitruvian.remote"], (0, 1, 87));
    assert!(listed(&loads("[]").unwrap()).is_empty());
}

#[test]
fn only_an_export_that_succeeded_counts() {
    let run = |conclusion: &str| {
        parse_export(
            &loads(&format!(
                r#"{{"head_sha":"e38b3cd685","conclusion":"{}",
                    "created_at":"2026-12-16T10:43:42Z","updated_at":"2026-12-16T10:50:38Z"}}"#,
                conclusion
            ))
            .unwrap(),
        )
    };
    assert_eq!(
        run("success"),
        Some(export("e38b3cd685", "10:43:42", "10:50:38"))
    );
    assert_eq!(run("failure"), None);
    assert_eq!(run("cancelled"), None);
}

// --------------------------------------------------------------- export

#[test]
fn the_export_of_a_merge_is_the_run_for_its_commit() {
    let p = publish(6683, "09:47:53", "10:43:40");
    let runs = [
        // The catalog pull request's own export, an hour before.
        export("sha6675", "09:47:10", "09:53:47"),
        export("sha6683", "10:43:42", "10:50:38"),
        export("sha6695", "12:59:28", "13:05:48"),
    ];
    assert_eq!(exported(&runs, &p), Some(t("10:50:38")));
    // GitHub can stamp the run a moment before the merge: the commit decides.
    let early = [export("sha6683", "10:43:39", "10:50:38")];
    assert_eq!(exported(&early, &p), Some(t("10:50:38")));
}

/// Pull request 6695 merged in one push with another: the run that exported
/// it carries the other's commit, 8025952c71, and started two seconds later.
#[test]
fn an_export_for_a_later_commit_carries_the_merge_too() {
    let p = publish(6695, "12:28:43", "12:59:26");
    let runs = [
        export("e8a1f5006e", "13:21:40", "13:27:59"),
        export("8025952c71", "12:59:28", "13:05:48"),
        export("sha6683", "10:43:42", "10:50:38"),
    ];
    assert_eq!(exported(&runs, &p), Some(t("13:05:48")));
    // One that started in the very second of the merge counts.
    let same = [export("8025952c71", "12:59:26", "13:05:48")];
    assert_eq!(exported(&same, &p), Some(t("13:05:48")));
}

/// Pull request 6442 on 13 December merged in one push with 6477. Each
/// commit got a run in the same second; the one for the later commit,
/// 6c4f8a98c6, finished 34 minutes before the one for 6442's own.
#[test]
fn the_first_export_to_finish_is_the_one_that_counts() {
    let p = publish(6442, "05:53:56", "10:33:14");
    let runs = [
        export("sha6442", "10:33:17", "11:43:58"),
        export("6c4f8a98c6", "10:33:17", "11:09:50"),
        export("a3727dabdf", "11:50:40", "12:17:34"),
    ];
    assert_eq!(exported(&runs, &p), Some(t("11:09:50")));
    let other_way: Vec<Export> = runs.iter().rev().cloned().collect();
    assert_eq!(exported(&other_way, &p), Some(t("11:09:50")));
}

#[test]
fn nothing_exported_yet_is_no_time() {
    let p = publish(6695, "12:28:43", "12:59:26");
    assert_eq!(
        exported(&[export("sha6683", "10:43:42", "10:50:38")], &p),
        None
    );
    assert_eq!(exported(&[], &p), None);
    let open = pull(
        6700,
        "chore(site): publish",
        PUBLISH_BRANCH,
        "13:00:00",
        None,
    );
    assert_eq!(
        exported(&[export("x", "13:30:00", "13:36:00")], &open),
        None
    );
}

// --------------------------------------------------------------- traces

#[test]
fn a_catalog_release_is_followed_to_the_website() {
    let built = speaker_built();
    assert_eq!(built.skipped, Vec::<String>::new());
    assert_eq!(built.unlisted, Vec::<String>::new());
    assert_eq!(built.unread, 0);
    let trace = &built.traces[0];
    assert_eq!(trace.release_pr, (6671, t("08:24:33")));
    assert_eq!(trace.changes, vec![(6666, t("07:51:52"))]);
    // The catalog's download, not the last file attached.
    assert_eq!(trace.file, Some(t("08:32:55")));
    assert_eq!(
        trace.route,
        Route::Catalog(Some(Listing {
            version: (1, 55, 3),
            bump: Some((t("08:34:27"), t("09:47:08"))),
            publish: (6683, t("10:43:40")),
            exported: Some(t("10:50:38")),
        }))
    );
    assert_eq!(trace.installable(), Some(t("10:50:38")));
    assert!(!trace.overtaken());
}

#[test]
fn the_steps_of_a_catalog_release_add_up_to_its_wait() {
    let steps = speaker_built().traces[0].steps();
    let seconds: Vec<i64> = steps
        .iter()
        .map(|s| (s.unwrap() * 60.0).round() as i64)
        .collect();
    // 32m41s to the release, 1m12s to publish it, 7m10s to the download,
    // 1m32s to open the catalog pull request, 72m41s to merge it, 56m32s to
    // merge the signed catalog, 6m58s to export.
    assert_eq!(seconds, vec![1961, 72, 430, 92, 4361, 3392, 418]);
    assert_eq!(seconds.iter().sum::<i64>(), t("10:50:38") - t("07:51:52"));
}

/// Remote 0.1.70 to 0.1.72 on 8 December: each came out before the catalog
/// pull request of the one before had merged, and the catalog went straight
/// to a later version.
#[test]
fn a_release_the_catalog_skipped_ships_with_the_version_that_overtook_it() {
    let (mut releases, mut pulls, mut exports) = speaker();
    releases[0] = with_files(
        release("vitruvian-speaker", "1.55.2", "08:25:45", &[6666]),
        &[("VitruvianSpeaker-1.55.2-tool.zip", "08:32:55")],
    );
    pulls[1] = release_pr(6671, "vitruvian-speaker", "1.55.2", "08:24:33");
    // Its own catalog pull request was closed when the next version came.
    pulls[2] = bump(6675, SPEAKER, "1.55.2", "08:34:27", None);
    pulls.push(bump(6690, SPEAKER, "1.55.3", "11:40:00", Some("12:20:00")));
    pulls.push(publish(6695, "12:28:43", "12:59:26"));
    exports.push(export("sha6695", "12:59:28", "13:05:48"));
    let built = build(
        &releases,
        &pulls,
        &[speaker_source()],
        &exports,
        &[
            ("sha6683", SPEAKER, "1.55.1"),
            ("sha6695", SPEAKER, "1.55.3"),
        ],
    );
    let trace = &built.traces[0];
    assert_eq!(
        trace.route,
        Route::Catalog(Some(Listing {
            version: (1, 55, 3),
            bump: Some((t("11:40:00"), t("12:20:00"))),
            publish: (6695, t("12:59:26")),
            exported: Some(t("13:05:48")),
        }))
    );
    assert!(trace.overtaken());
    assert_eq!(trace.installable(), Some(t("13:05:48")));
    // Still one unbroken line from the change to the website.
    let total: f64 = trace.steps().iter().map(|s| s.unwrap()).sum();
    assert_eq!((total * 60.0).round() as i64, t("13:05:48") - t("07:51:52"));
}

#[test]
fn a_signed_catalog_from_before_the_release_is_not_asked_about() {
    let (releases, mut pulls, exports) = speaker();
    pulls.push(publish(6649, "02:09:39", "02:28:19"));
    pulls.push(publish(6660, "08:00:00", "08:25:45"));
    let mut asked: Vec<String> = Vec::new();
    let mut site = |sha: &str| -> Listed {
        asked.push(sha.to_string());
        Ok([(SPEAKER.to_string(), (1, 55, 3))].into_iter().collect())
    };
    let built = traces(&releases, &pulls, &[speaker_source()], &exports, &mut site).unwrap();
    // Not 6649, and not 6660, which merged in the second it was published.
    assert_eq!(asked, vec!["sha6683"]);
    assert!(matches!(&built.traces[0].route, Route::Catalog(Some(l)) if l.publish.0 == 6683));
}

#[test]
fn signed_catalogs_are_tried_in_the_order_they_merged() {
    let (releases, mut pulls, mut exports) = speaker();
    // Listed newest first, as GitHub lists pull requests.
    pulls.insert(0, publish(6695, "12:28:43", "12:59:26"));
    exports.push(export("sha6695", "12:59:28", "13:05:48"));
    let built = build(
        &releases,
        &pulls,
        &[speaker_source()],
        &exports,
        &[
            ("sha6683", SPEAKER, "1.55.3"),
            ("sha6695", SPEAKER, "1.55.3"),
        ],
    );
    assert_eq!(built.traces[0].installable(), Some(t("10:50:38")));
}

#[test]
fn only_a_merged_pull_request_from_the_publish_branch_is_a_signed_catalog() {
    let (releases, mut pulls, exports) = speaker();
    // The catalog pull request and a person's change, both merged after the
    // release, and a signed catalog still open: none of them is asked about.
    pulls.push(change(6679, "09:00:00"));
    pulls.push(pull(
        6696,
        "chore(site): publish",
        PUBLISH_BRANCH,
        "13:00:00",
        None,
    ));
    let mut asked: Vec<String> = Vec::new();
    let mut site = |sha: &str| -> Listed {
        asked.push(sha.to_string());
        Ok(HashMap::from([(SPEAKER.to_string(), (1, 55, 2))]))
    };
    traces(&releases, &pulls, &[speaker_source()], &exports, &mut site).unwrap();
    assert_eq!(asked, vec!["sha6683"]);
}

/// Courier 0.3.43: released on 2 December, six days before a person first
/// listed Courier in the catalog.
#[test]
fn a_release_from_before_its_tool_was_listed_is_left_out() {
    let (releases, mut pulls, exports) = speaker();
    // A later signed catalog does list it: a person added the tool.
    pulls.push(publish(6695, "12:28:43", "12:59:26"));
    let built = build(
        &releases,
        &pulls,
        &[speaker_source()],
        &exports,
        &[
            ("sha6683", "dev.vitruvian.remote", "0.1.87"),
            ("sha6695", SPEAKER, "1.55.3"),
        ],
    );
    assert_eq!(built.traces, Vec::new());
    assert_eq!(built.unlisted, vec!["vitruvian-speaker-v1.55.3"]);
}

#[test]
fn a_tool_missing_from_a_later_catalog_only_is_still_waiting() {
    let (releases, mut pulls, exports) = speaker();
    pulls.push(publish(6695, "12:28:43", "12:59:26"));
    let built = build(
        &releases,
        &pulls,
        &[speaker_source()],
        &exports,
        &[("sha6683", SPEAKER, "1.55.2")],
    );
    assert_eq!(built.unlisted, Vec::<String>::new());
    assert_eq!(built.traces[0].route, Route::Catalog(None));
}

#[test]
fn a_catalog_release_is_not_installable_until_listed_and_exported() {
    let (releases, pulls, exports) = speaker();
    let source = [speaker_source()];
    // The signed catalog still lists the version before.
    let behind = build(
        &releases,
        &pulls,
        &source,
        &exports,
        &[("sha6683", SPEAKER, "1.55.2")],
    );
    assert_eq!(behind.traces[0].route, Route::Catalog(None));
    assert_eq!(behind.traces[0].installable(), None);
    // No signed catalog has merged since the release.
    let none = build(&releases, &pulls[..3], &source, &exports, &[]);
    assert_eq!(none.traces[0].route, Route::Catalog(None));
    // Listed and merged, but the website has not been exported.
    let unexported = build(
        &releases,
        &pulls,
        &source,
        &[],
        &[("sha6683", SPEAKER, "1.55.3")],
    );
    assert!(matches!(&unexported.traces[0].route, Route::Catalog(Some(l)) if l.exported.is_none()));
    assert_eq!(unexported.traces[0].installable(), None);
    assert_eq!(unexported.traces[0].steps()[6], None);
}

#[test]
fn the_catalog_pull_request_must_have_merged_before_the_signed_catalog() {
    let (releases, mut pulls, exports) = speaker();
    // A person listed the version; the bot's pull request merged afterwards.
    pulls[2] = bump(6675, SPEAKER, "1.55.3", "08:34:27", Some("11:30:00"));
    let built = build(
        &releases,
        &pulls,
        &[speaker_source()],
        &exports,
        &[("sha6683", SPEAKER, "1.55.3")],
    );
    let Route::Catalog(Some(listing)) = &built.traces[0].route else {
        panic!("{:?}", built.traces[0].route)
    };
    assert_eq!(listing.bump, None);
    let steps = built.traces[0].steps();
    assert_eq!((steps[3], steps[4], steps[5]), (None, None, None));
    assert!(steps[6].is_some());
    assert_eq!(built.traces[0].installable(), Some(t("10:50:38")));
}

/// Vitruvian Code 1.59.0: its files are built in its mirror repository, so
/// this repository's release holds none.
#[test]
fn a_tool_built_in_a_mirror_has_no_file_here() {
    let id = "dev.vitruvian.code";
    let releases = [release("vitruvian-code", "1.59.0", "03:43:00", &[6400])];
    let pulls = [
        change(6400, "02:10:00"),
        release_pr(6410, "vitruvian-code", "1.59.0", "03:37:00"),
        bump(6420, id, "1.59.0", "04:11:00", Some("05:12:00")),
        publish(6430, "05:13:00", "06:01:00"),
    ];
    let source = Source {
        id: id.into(),
        component: "vitruvian-code".into(),
        file: None,
    };
    let built = build(
        &releases,
        &pulls,
        &[source],
        &[export("sha6430", "06:01:02", "06:08:00")],
        &[("sha6430", id, "1.59.0")],
    );
    let trace = &built.traces[0];
    assert_eq!(trace.file, None);
    let steps = trace.steps();
    assert_eq!(steps[2], None);
    // From publication: the mirror's build is inside this step.
    assert_eq!(steps[3], Some(28.0));
    assert_eq!(trace.installable(), Some(t("06:08:00")));
}

/// Atrium 3.114.0: its DMGs are attached by the delivery workflow, and the
/// app's own updater reads them from the release.
#[test]
fn a_release_of_files_is_installable_when_the_last_is_attached() {
    let files = [
        ("VitruvianAtrium-3.114.0-arm64.dmg", "12:14:02"),
        ("VitruvianAtrium-3.114.0.dmg", "12:14:25"),
        ("VitruvianAtrium-3.114.0-universal.zip", "12:14:14"),
    ];
    let releases = [with_files(
        release("vitruvian-atrium", "3.114.0", "12:00:29", &[6680]),
        &files,
    )];
    let pulls = [
        change(6680, "10:56:00"),
        release_pr(6692, "vitruvian-atrium", "3.114.0", "11:59:40"),
    ];
    let built = build(&releases, &pulls, &[speaker_source()], &[], &[]);
    let trace = &built.traces[0];
    assert_eq!(trace.route, Route::Files);
    assert_eq!(trace.file, Some(t("12:14:25")));
    assert_eq!(trace.installable(), Some(t("12:14:25")));
    let steps = trace.steps();
    assert_eq!(
        steps[2],
        Some((t("12:14:25") - t("12:00:29")) as f64 / 60.0)
    );
    assert!(steps[3..].iter().all(Option::is_none));
}

#[test]
fn a_release_still_waiting_for_its_files_is_not_installable() {
    let releases = [
        with_files(
            release("vitruvian-atrium", "3.113.0", "02:00:00", &[]),
            &[("VitruvianAtrium-3.113.0.dmg", "02:14:00")],
        ),
        release("vitruvian-atrium", "3.114.0", "12:00:29", &[]),
        // Another product's files say nothing about this one.
        release("vitruvian-sdk", "1.12.0", "09:44:58", &[]),
    ];
    let pulls = [
        release_pr(6500, "vitruvian-atrium", "3.113.0", "01:59:00"),
        release_pr(6692, "vitruvian-atrium", "3.114.0", "11:59:40"),
        release_pr(6310, "vitruvian-sdk", "1.12.0", "09:44:20"),
    ];
    let built = build(&releases, &pulls, &[], &[], &[]);
    assert_eq!(built.traces[1].route, Route::Files);
    assert_eq!(built.traces[1].installable(), None);
    assert_eq!(built.traces[2].route, Route::Tag);
}

/// The SDK attaches nothing: the release is the whole of it.
#[test]
fn a_product_with_no_files_is_installable_when_published() {
    let releases = [release("vitruvian-sdk", "1.12.0", "09:44:58", &[6300])];
    let pulls = [
        change(6300, "09:01:00"),
        release_pr(6310, "vitruvian-sdk", "1.12.0", "09:44:20"),
    ];
    let built = build(&releases, &pulls, &[speaker_source()], &[], &[]);
    let trace = &built.traces[0];
    assert_eq!(trace.route, Route::Tag);
    assert_eq!(trace.file, None);
    assert_eq!(trace.installable(), Some(t("09:44:58")));
    assert_eq!(trace.steps()[2], None);
}

/// `vitruvian-v3.114.0` repeats Atrium's release under the name older Macs
/// look for. No release pull request made it.
#[test]
fn a_release_with_no_release_pull_request_is_skipped() {
    let (mut releases, mut pulls, exports) = speaker();
    releases.push(release("vitruvian", "3.114.0", "12:00:37", &[]));
    // Open, so not a release yet.
    releases.push(release("vitruvian-hub", "0.1.20", "13:00:00", &[]));
    pulls.push(pull(
        6699,
        "chore(main): release vitruvian-hub 0.1.20",
        "release-please--branches--main--components--vitruvian-hub",
        "12:50:00",
        None,
    ));
    let built = build(
        &releases,
        &pulls,
        &[speaker_source()],
        &exports,
        &[("sha6683", SPEAKER, "1.55.3")],
    );
    assert_eq!(built.traces.len(), 1);
    assert_eq!(
        built.skipped,
        vec!["vitruvian-v3.114.0", "vitruvian-hub-v0.1.20"]
    );
}

#[test]
fn the_release_pull_request_is_the_one_whose_title_names_the_version() {
    let (releases, mut pulls, exports) = speaker();
    // The release before, from the same branch, listed first.
    pulls.insert(
        0,
        release_pr(6644, "vitruvian-speaker", "1.55.2", "02:01:00"),
    );
    // Another component whose name ends the same way.
    pulls.insert(
        0,
        pull(
            6600,
            "chore(main): release vitruvian-speaker 1.55.3",
            "release-please--branches--main--components--not-vitruvian-speaker",
            "01:00:00",
            Some("01:30:00"),
        ),
    );
    // A person's pull request that happens to carry the title.
    pulls.insert(
        0,
        pull(
            6601,
            "chore(main): release vitruvian-speaker 1.55.3",
            "fix/redo-the-release",
            "01:00:00",
            Some("01:40:00"),
        ),
    );
    let built = build(
        &releases,
        &pulls,
        &[speaker_source()],
        &exports,
        &[("sha6683", SPEAKER, "1.55.3")],
    );
    assert_eq!(built.traces[0].release_pr, (6671, t("08:24:33")));
}

#[test]
fn a_change_counts_only_if_it_merged_before_the_release() {
    let (mut releases, mut pulls, exports) = speaker();
    releases[0].changes = vec![6000, 6660, 6665, 6666, 6670];
    // 6000 is not a pull request the report read; 6660 never merged; 6670
    // merged after the release pull request did.
    pulls.push(pull(6660, "fix: closed", "fix/closed", "06:00:00", None));
    pulls.push(change(6665, "08:24:33"));
    pulls.push(change(6670, "08:24:34"));
    let built = build(
        &releases,
        &pulls,
        &[speaker_source()],
        &exports,
        &[("sha6683", SPEAKER, "1.55.3")],
    );
    assert_eq!(
        built.traces[0].changes,
        vec![(6665, t("08:24:33")), (6666, t("07:51:52"))]
    );
    assert_eq!(built.unread, 3);
    // The first step is timed from the last of them.
    assert_eq!(built.traces[0].steps()[0], Some(0.0));
}

#[test]
fn a_catalog_that_cannot_be_read_stops_the_report() {
    let (releases, pulls, exports) = speaker();
    let mut site = |_: &str| -> Listed { Err("HTTP Error 502".into()) };
    assert_eq!(
        traces(&releases, &pulls, &[speaker_source()], &exports, &mut site),
        Err("HTTP Error 502".to_string())
    );
}

// --------------------------------------------------------------- report

#[test]
fn a_span_reads_as_minutes_hours_or_days() {
    assert_eq!(span(0.4), "0 min");
    assert_eq!(span(47.0), "47 min");
    assert_eq!(span(59.4), "59 min");
    assert_eq!(span(59.6), "1h 00m");
    assert_eq!(span(178.77), "2h 59m");
    assert_eq!(span(47.0 * 60.0 + 59.0), "47h 59m");
    assert_eq!(span(48.0 * 60.0), "2d 0h");
    assert_eq!(span(5.0 * 1440.0 + 18.0 * 60.0 + 20.0), "5d 18h");
    assert_eq!(span(-3.0), "0 min");
}

/// One release by each route, one the catalog skipped, and one still on its
/// way.
fn mixed() -> Built {
    let (mut releases, mut pulls, mut exports) = speaker();
    // Speaker 1.55.2, overtaken by 1.55.3: two changes.
    releases.push(with_files(
        release("vitruvian-speaker", "1.55.2", "02:03:00", &[6640, 6641]),
        &[("VitruvianSpeaker-1.55.2-tool.zip", "02:10:00")],
    ));
    pulls.push(change(6640, "01:20:00"));
    pulls.push(change(6641, "01:30:00"));
    pulls.push(release_pr(6644, "vitruvian-speaker", "1.55.2", "02:01:00"));
    pulls.push(publish(6649, "02:09:39", "02:28:19"));
    exports.push(export("sha6649", "02:28:21", "02:33:39"));
    // Speaker 1.55.4: published, no signed catalog since.
    releases.push(release("vitruvian-speaker", "1.55.4", "13:40:00", &[6700]));
    pulls.push(change(6700, "13:00:00"));
    pulls.push(release_pr(6705, "vitruvian-speaker", "1.55.4", "13:39:00"));
    // Atrium, as files.
    releases.push(with_files(
        release("vitruvian-atrium", "3.114.0", "12:00:29", &[6680]),
        &[("VitruvianAtrium-3.114.0.dmg", "12:14:25")],
    ));
    pulls.push(change(6680, "10:56:00"));
    pulls.push(release_pr(6692, "vitruvian-atrium", "3.114.0", "11:59:40"));
    // The SDK, as the release itself. 6999 is not a pull request.
    releases.push(release(
        "vitruvian-sdk",
        "1.12.0",
        "09:44:58",
        &[6300, 6999],
    ));
    pulls.push(change(6300, "09:01:00"));
    pulls.push(release_pr(6310, "vitruvian-sdk", "1.12.0", "09:44:20"));
    // Atrium's second name, and a Hub release from before Hub was listed.
    releases.push(release("vitruvian", "3.114.0", "12:00:37", &[]));
    releases.push(release("vitruvian-hub", "0.1.1", "09:00:00", &[]));
    pulls.push(release_pr(6200, "vitruvian-hub", "0.1.1", "08:59:00"));
    let hub = Source {
        id: "dev.vitruvian.hub".into(),
        component: "vitruvian-hub".into(),
        file: Some("VitruvianHub-{version}-tool.zip".into()),
    };
    build(
        &releases,
        &pulls,
        &[speaker_source(), hub],
        &exports,
        &[
            ("sha6649", SPEAKER, "1.55.1"),
            ("sha6683", SPEAKER, "1.55.3"),
        ],
    )
}

fn mixed_report() -> String {
    report(&Report {
        repo: REPO,
        since: t("00:00:00"),
        until: t("18:00:00"),
        built: &mixed(),
    })
}

#[test]
fn the_report_counts_what_it_followed_and_what_it_left_out() {
    let out = mixed_report();
    let head: Vec<&str> = out.lines().take(6).collect();
    assert_eq!(
        head,
        vec![
            "# Merge to installable: VitruvianSoftware/vitruvian-core, 2026-12-16 00:00 to 2026-12-16 18:00 UTC",
            "",
            "5 releases of 3 products published in this window, carrying 6 changes named in the release notes.",
            "Left out: 1 release with no release pull request (for example `vitruvian-v3.114.0`).",
            "Left out: 1 release of a tool the catalog did not list yet (for example `vitruvian-hub-v0.1.1`).",
            "Not counted: 1 change that the notes name but that did not merge before the release.",
        ]
    );
}

#[test]
fn the_report_gives_each_route_its_times() {
    let out = mixed_report();
    // 1.55.3's change waited 2h 59m; 1.55.2's two waited from 01:20 and
    // 01:30 to the same 10:50:38. Nearest rank: the median of three is the
    // second, the p90 the third. 1.55.4 is not installable and adds nothing
    // but its release and its change.
    assert_eq!(
        table(&out, "## By route to the user"),
        vec![
            "| tool catalog | 1 | 3 | 4 | median 9h 21m, p90 9h 31m | median 2h 26m, p90 8h 50m | 1 |",
            "| release files | 1 | 1 | 1 | median 1h 18m, p90 1h 18m | median 15 min, p90 15 min | 0 |",
            "| the release itself | 1 | 1 | 1 | median 44 min, p90 44 min | median 1 min, p90 1 min | 0 |",
        ]
    );
}

#[test]
fn the_report_lists_products_by_how_much_they_shipped() {
    let out = mixed_report();
    assert_eq!(
        table(&out, "## By product"),
        vec![
            "| vitruvian-speaker | tool catalog | 3 | 4 | median 9h 21m, p90 9h 31m | median 2h 26m, p90 8h 50m | 1 |",
            "| vitruvian-atrium | release files | 1 | 1 | median 1h 18m, p90 1h 18m | median 15 min, p90 15 min | 0 |",
            "| vitruvian-sdk | the release itself | 1 | 1 | median 44 min, p90 44 min | median 1 min, p90 1 min | 0 |",
        ]
    );
}

#[test]
fn products_that_shipped_the_same_are_listed_by_name() {
    let releases = [
        release("b-tool", "1.0.0", "09:00:00", &[]),
        release("a-tool", "1.0.0", "09:00:00", &[]),
        release("c-tool", "1.0.0", "09:00:00", &[]),
        release("c-tool", "1.0.1", "10:00:00", &[]),
    ];
    let pulls = [
        release_pr(1, "b-tool", "1.0.0", "08:59:00"),
        release_pr(2, "a-tool", "1.0.0", "08:59:00"),
        release_pr(3, "c-tool", "1.0.0", "08:59:00"),
        release_pr(4, "c-tool", "1.0.1", "09:59:00"),
    ];
    let built = build(&releases, &pulls, &[], &[], &[]);
    let out = report(&Report {
        repo: REPO,
        since: t("00:00:00"),
        until: t("18:00:00"),
        built: &built,
    });
    let names: Vec<&str> = table(&out, "## By product")
        .iter()
        .map(|l| l.split('|').nth(1).unwrap().trim())
        .collect();
    assert_eq!(names, vec!["c-tool", "a-tool", "b-tool"]);
}

#[test]
fn a_product_with_more_changes_comes_before_one_with_more_releases() {
    let releases = [
        release("many-releases", "1.0.0", "09:00:00", &[10]),
        release("many-releases", "1.0.1", "10:00:00", &[]),
        release("many-changes", "1.0.0", "09:00:00", &[11, 12]),
    ];
    let pulls = [
        change(10, "08:00:00"),
        change(11, "08:00:00"),
        change(12, "08:00:00"),
        release_pr(1, "many-releases", "1.0.0", "08:59:00"),
        release_pr(2, "many-releases", "1.0.1", "09:59:00"),
        release_pr(3, "many-changes", "1.0.0", "08:59:00"),
    ];
    let built = build(&releases, &pulls, &[], &[], &[]);
    let out = report(&Report {
        repo: REPO,
        since: t("00:00:00"),
        until: t("18:00:00"),
        built: &built,
    });
    let rows = table(&out, "## By product");
    assert!(rows[0].starts_with("| many-changes | the release itself | 1 | 2 |"));
    assert!(rows[1].starts_with("| many-releases | the release itself | 2 | 1 |"));
}

#[test]
fn the_report_gives_the_median_of_each_step() {
    let out = mixed_report();
    assert!(out.contains(
        "| Releases of | Release PR merged | Release published | Files attached | Catalog PR opened | Catalog PR merged | Signed catalog merged | Website exported |\n|---|---|---|---|---|---|---|---|\n"
    ));
    let rows = table(&out, "## Where the time goes");
    // Speaker's three releases: 31, 33 and 39 minutes to the release pull
    // request; a download for two of them (7 minutes each); 1.55.2 waited
    // 6h 24m for the catalog pull request that listed 1.55.3, so the median
    // of the two is the lower, 2 minutes.
    assert_eq!(
        rows[0],
        "| all by tool catalog | 33 min | 1 min | 7 min | 2 min | 1h 13m | 57 min | 7 min |"
    );
    assert_eq!(
        rows[1],
        "| all by release files | 1h 04m | 1 min | 14 min | \u{2013} | \u{2013} | \u{2013} | \u{2013} |"
    );
    assert_eq!(
        rows[2],
        "| all by the release itself | 43 min | 1 min | \u{2013} | \u{2013} | \u{2013} | \u{2013} | \u{2013} |"
    );
    assert_eq!(
        rows[3],
        rows[0].replace("all by tool catalog", "vitruvian-speaker")
    );
    assert_eq!(rows.len(), 6);
}

#[test]
fn the_report_names_what_the_catalog_skipped_and_what_is_still_waiting() {
    let out = mixed_report();
    assert!(
        out.contains(
            "1 of 3 releases through the tool catalog never appeared in it: a later version was \
             listed first, and their changes shipped in that one (vitruvian-speaker 1)."
        ),
        "{}",
        out
    );
    assert!(out.contains("## Not installable yet\n\n`vitruvian-speaker-v1.55.4`.\n"));
}

#[test]
fn the_report_ranks_the_slowest_releases_with_their_longest_step() {
    let out = mixed_report();
    assert_eq!(
        table(&out, "## Slowest releases"),
        vec![
            "| vitruvian-speaker-v1.55.2 | 2026-12-16 02:01 | 8h 50m | Catalog PR opened, 6h 24m |",
            "| vitruvian-speaker-v1.55.3 | 2026-12-16 08:24 | 2h 26m | Catalog PR merged, 1h 13m |",
            "| vitruvian-atrium-v3.114.0 | 2026-12-16 11:59 | 15 min | Files attached, 14 min |",
            "| vitruvian-sdk-v1.12.0 | 2026-12-16 09:44 | 1 min | Release published, 1 min |",
        ]
    );
}

#[test]
fn the_report_shows_no_more_than_five_slow_releases_or_ten_waiting() {
    let mut releases = Vec::new();
    let mut pulls = Vec::new();
    for i in 0..12u64 {
        let v = format!("1.0.{}", i);
        releases.push(release("vitruvian-atrium", &v, "09:00:00", &[]));
        pulls.push(release_pr(7000 + i, "vitruvian-atrium", &v, "08:59:00"));
    }
    for i in 0..7u64 {
        let v = format!("2.0.{}", i);
        releases.push(with_files(
            release("vitruvian-atrium", &v, "10:00:00", &[]),
            &[("a.dmg", "10:10:00")],
        ));
        pulls.push(release_pr(7100 + i, "vitruvian-atrium", &v, "09:59:00"));
    }
    let built = build(&releases, &pulls, &[], &[], &[]);
    let out = report(&Report {
        repo: REPO,
        since: t("00:00:00"),
        until: t("18:00:00"),
        built: &built,
    });
    assert_eq!(table(&out, "## Slowest releases").len(), 5);
    assert!(
        out.contains("`vitruvian-atrium-v1.0.9` and 2 more.\n"),
        "{}",
        out
    );
    assert!(!out.contains("## Releases the catalog skipped"));
}

#[test]
fn a_window_with_no_releases_still_reports() {
    let out = report(&Report {
        repo: REPO,
        since: t("00:00:00"),
        until: t("18:00:00"),
        built: &Built::default(),
    });
    assert!(out.contains("0 releases of 0 products published in this window, carrying 0 changes"));
    assert!(!out.contains("Left out"));
    assert!(!out.contains("Not counted"));
    assert!(!out.contains("## Slowest releases"));
    assert!(!out.contains("## Not installable yet"));
    assert!(out.contains("## How to read this"));
}
