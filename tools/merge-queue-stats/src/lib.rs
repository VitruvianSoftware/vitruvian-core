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

//! merge_queue_stats.py in Rust, standard library only: the same command
//! line, the same GitHub requests, the same report. The parity test
//! (merge_queue_stats_rs_parity_test.py) holds the two together.

pub use vitruvian_pycompat::argparse;
pub mod flow;
pub mod http;
pub use vitruvian_pycompat::json;
pub use vitruvian_pycompat::pyerr;
pub use vitruvian_pycompat::pystr;
pub mod pytime;
pub mod release;
pub mod runners;
pub mod stats;

use std::io::Write;
use std::process::Command;

use argparse::{Kind, Opt, Parser};
use json::Value;
use pyerr::Crash;
use stats::Time;

pub const DEFAULT_API: &str = "https://api.github.com";

pub const QUERY: &str = "
query($q: String!, $after: String) {
  search(query: $q, type: ISSUE, first: 50, after: $after) {
    pageInfo { hasNextPage endCursor }
    nodes {
      ... on PullRequest {
        number
        mergedAt
        timelineItems(first: 100, itemTypes: [ADDED_TO_MERGE_QUEUE_EVENT, REMOVED_FROM_MERGE_QUEUE_EVENT]) {
          nodes {
            __typename
            ... on AddedToMergeQueueEvent { createdAt }
            ... on RemovedFromMergeQueueEvent { createdAt reason actor { login } }
          }
        }
      }
    }
  }
}
";

/// What stops a fetch: an error the script catches and reports (URLError,
/// RuntimeError, KeyError), or one it does not.
#[derive(Debug)]
pub enum Fail {
    Caught(String),
    Crash(Crash),
    /// The report would not do what was asked, and says why: nothing failed.
    Refused(String),
}

impl From<Crash> for Fail {
    fn from(c: Crash) -> Fail {
        if c.class == "KeyError" {
            Fail::Caught(c.msg)
        } else {
            Fail::Crash(c)
        }
    }
}

/// `json.load` on a response: bytes in whichever UTF the start suggests.
fn decode_json(body: &[u8]) -> Result<Value, Crash> {
    let units = |b: &[u8], n: usize, be: bool| -> Vec<u32> {
        b.chunks(n)
            .filter(|c| c.len() == n)
            .map(|c| {
                c.iter().enumerate().fold(0u32, |acc, (i, x)| {
                    let shift = if be { (n - 1 - i) * 8 } else { i * 8 };
                    acc | (*x as u32) << shift
                })
            })
            .collect()
    };
    let bad = |what: &str| {
        Crash::new(
            "UnicodeDecodeError",
            format!("'{}' codec can't decode bytes", what),
        )
    };
    let text = if body.starts_with(&[0, 0, 0xFE, 0xFF]) || body.starts_with(&[0xFF, 0xFE, 0, 0]) {
        let be = body[0] == 0;
        utf32(&units(&body[4..], 4, be)).ok_or_else(|| bad("utf-32"))?
    } else if body.starts_with(&[0xFE, 0xFF]) || body.starts_with(&[0xFF, 0xFE]) {
        let be = body[0] == 0xFE;
        String::from_utf16(
            &units(&body[2..], 2, be)
                .iter()
                .map(|u| *u as u16)
                .collect::<Vec<_>>(),
        )
        .map_err(|_| bad("utf-16"))?
    } else if let Some(rest) = body.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8(rest.to_vec()).map_err(|_| bad("utf-8"))?
    } else if body.len() >= 4 && body[0] == 0 {
        if body[1] != 0 {
            String::from_utf16(
                &units(body, 2, true)
                    .iter()
                    .map(|u| *u as u16)
                    .collect::<Vec<_>>(),
            )
            .map_err(|_| bad("utf-16-be"))?
        } else {
            utf32(&units(body, 4, true)).ok_or_else(|| bad("utf-32-be"))?
        }
    } else if body.len() >= 4 && body[1] == 0 {
        if body[2] != 0 || body[3] != 0 {
            String::from_utf16(
                &units(body, 2, false)
                    .iter()
                    .map(|u| *u as u16)
                    .collect::<Vec<_>>(),
            )
            .map_err(|_| bad("utf-16-le"))?
        } else {
            utf32(&units(body, 4, false)).ok_or_else(|| bad("utf-32-le"))?
        }
    } else if body.len() == 2 && (body[0] == 0 || body[1] == 0) {
        let be = body[0] == 0;
        String::from_utf16(
            &units(body, 2, be)
                .iter()
                .map(|u| *u as u16)
                .collect::<Vec<_>>(),
        )
        .map_err(|_| bad("utf-16"))?
    } else {
        String::from_utf8(body.to_vec()).map_err(|_| bad("utf-8"))?
    };
    json::loads(&text).map_err(|e| Crash::new("json.decoder.JSONDecodeError", e.to_string()))
}

fn utf32(units: &[u32]) -> Option<String> {
    units.iter().map(|u| char::from_u32(*u)).collect()
}

/// Requests this process has sent to GitHub. A token is allowed a few
/// thousand an hour for everything it does, so `--runners` keeps count.
static REQUESTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn requests() -> usize {
    REQUESTS.load(std::sync::atomic::Ordering::Relaxed)
}

/// `call`: one API request, its JSON back.
fn call(
    api: &str,
    tok: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, Fail> {
    call_as(api, tok, method, path, body, "application/vnd.github+json")
}

/// `call`, asking for the response in the media type `accept` names.
fn call_as(
    api: &str,
    tok: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
    accept: &str,
) -> Result<Value, Fail> {
    REQUESTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let url = format!("{}{}", api, path);
    let data = body.map(|b| json::dumps(b).into_bytes());
    let headers = [
        ("Authorization", format!("Bearer {}", tok)),
        ("Accept", accept.to_string()),
        ("X-GitHub-Api-Version", "2022-11-28".to_string()),
    ];
    let req = http::Request {
        method,
        url: &url,
        headers: &headers,
        body: data.as_deref(),
        timeout: 60,
    };
    match http::send(&req) {
        Ok(bytes) => Ok(decode_json(&bytes)?),
        Err(http::Error::Url(m)) => Err(Fail::Caught(m)),
        Err(http::Error::Value(m)) => Err(Fail::Crash(Crash::new("ValueError", m))),
        Err(http::Error::Invalid(class, m)) => Err(Fail::Crash(Crash::new(class, m))),
    }
}

fn stamp(t: Time) -> String {
    pytime::format(t.micros, "%Y-%m-%dT%H:%M:%SZ")
}

/// `urllib.parse.quote` with its default safe "/".
fn quote(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn obj(items: Vec<(&str, Value)>) -> Value {
    Value::Obj(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

pub fn fetch_pulls(
    api: &str,
    tok: &str,
    repo: &str,
    since: Time,
    until: Time,
) -> Result<Vec<Value>, Fail> {
    let query = format!(
        "repo:{} is:pr base:main updated:{}..{}",
        repo,
        stamp(since),
        stamp(until)
    );
    let mut pulls = Vec::new();
    let mut after = Value::Null;
    loop {
        let body = obj(vec![
            ("query", Value::Str(QUERY.into())),
            (
                "variables",
                obj(vec![
                    ("q", Value::Str(query.clone())),
                    ("after", after.clone()),
                ]),
            ),
        ]);
        let data = call(api, tok, "POST", "/graphql", Some(&body))?;
        let errors = pyerr::get_or(&data, "errors", Value::Null)?;
        if errors.truthy() {
            return Err(Fail::Caught(errors.py_str()));
        }
        let page = pyerr::index(&pyerr::index(&data, "data")?, "search")?;
        for n in pyerr::iterate(&pyerr::index(&page, "nodes")?)? {
            if n.truthy() {
                pulls.push(n);
            }
        }
        let info = pyerr::index(&page, "pageInfo")?;
        if !pyerr::index(&info, "hasNextPage")?.truthy() {
            return Ok(pulls);
        }
        after = pyerr::index(&info, "endCursor")?;
    }
}

pub fn fetch_runs(
    api: &str,
    tok: &str,
    repo: &str,
    since: Time,
    until: Time,
) -> Result<Vec<Value>, Fail> {
    let created = quote(&format!("{}..{}", stamp(since), stamp(until)));
    let mut runs = Vec::new();
    for status in ["failure", "timed_out"] {
        let mut page = 1;
        loop {
            let path = format!(
                "/repos/{}/actions/runs?branch=main&event=push&status={}&created={}&per_page=100&page={}",
                repo, status, created, page
            );
            let data = call(api, tok, "GET", &path, None)?;
            runs.extend(pyerr::iterate(&pyerr::index(&data, "workflow_runs")?)?);
            if pyerr::len(&pyerr::index(&data, "workflow_runs")?)? < 100 {
                break;
            }
            page += 1;
        }
    }
    Ok(runs)
}

/// One GET, tried twice: `--flow` makes well over a thousand requests, and
/// one dropped connection should not cost the whole run.
fn get(api: &str, tok: &str, path: &str) -> Result<Value, Fail> {
    get_as(api, tok, path, "application/vnd.github+json")
}

fn get_as(api: &str, tok: &str, path: &str, accept: &str) -> Result<Value, Fail> {
    match call_as(api, tok, "GET", path, None, accept) {
        Err(Fail::Caught(_)) => {
            std::thread::sleep(std::time::Duration::from_secs(2));
            call_as(api, tok, "GET", path, None, accept)
        }
        other => other,
    }
}

/// A JSON file in the repository, as it is at `at` (a commit, or None for
/// the default branch): the file itself, not GitHub's description of it.
fn get_file(api: &str, tok: &str, repo: &str, path: &str, at: Option<&str>) -> Result<Value, Fail> {
    let at = at.map_or(String::new(), |sha| format!("?ref={}", quote(sha)));
    get_as(
        api,
        tok,
        &format!("/repos/{}/contents/{}{}", repo, quote(path), at),
        "application/vnd.github.raw+json",
    )
}

/// Every page of a REST list. `key` names the array inside an object
/// response (`jobs`); None when the response is the array itself.
fn pages(api: &str, tok: &str, path: &str, key: Option<&str>) -> Result<Vec<Value>, Fail> {
    let sep = if path.contains('?') { '&' } else { '?' };
    let mut out = Vec::new();
    let mut page = 1;
    loop {
        let data = get(
            api,
            tok,
            &format!("{}{}per_page=100&page={}", path, sep, page),
        )?;
        let items = match key {
            Some(k) => pyerr::iterate(&pyerr::index(&data, k)?)?,
            None => pyerr::iterate(&data)?,
        };
        let n = items.len();
        out.extend(items);
        if n < 100 {
            return Ok(out);
        }
        page += 1;
    }
}

fn stamp_secs(t: i64) -> String {
    pytime::format(t * 1_000_000, "%Y-%m-%dT%H:%M:%SZ")
}

/// Pull requests into main touched since `since`, newest change first.
pub fn fetch_pull_list(
    api: &str,
    tok: &str,
    repo: &str,
    since: i64,
) -> Result<Vec<flow::Pull>, Fail> {
    Ok(fetch_pull_values(api, tok, repo, since)?
        .iter()
        .filter_map(flow::parse_pull)
        .collect())
}

/// `fetch_pull_list`, each pull request as GitHub describes it.
fn fetch_pull_values(api: &str, tok: &str, repo: &str, since: i64) -> Result<Vec<Value>, Fail> {
    let mut out: Vec<Value> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut page = 1;
    loop {
        let path = format!(
            "/repos/{}/pulls?state=all&base=main&sort=updated&direction=desc&per_page=100&page={}",
            repo, page
        );
        let items = pyerr::iterate(&get(api, tok, &path)?)?;
        let mut older = false;
        for v in &items {
            let Some(p) = flow::parse_pull(v) else {
                continue;
            };
            if p.updated < since {
                older = true;
            } else if seen.insert(p.number) {
                out.push(v.clone());
            }
        }
        if older || items.len() < 100 {
            return Ok(out);
        }
        page += 1;
    }
}

/// Merge-queue workflow runs created from `since` to `until`, both included.
/// GitHub lists at most 1,000 runs for one query, so a busier span is halved
/// until each half fits.
pub fn fetch_queue_runs(
    api: &str,
    tok: &str,
    repo: &str,
    since: i64,
    until: i64,
) -> Result<Vec<flow::Run>, Fail> {
    let list = "actions/runs?event=merge_group";
    let mut out: Vec<flow::Run> = fetch_run_values(api, tok, repo, list, since, until)?
        .iter()
        .filter_map(flow::parse_run)
        .collect();
    out.sort_by_key(|r| r.id);
    out.dedup_by_key(|r| r.id);
    Ok(out)
}

/// The workflow runs of `list` (a runs listing and its filter) created from
/// `since` to `until`, both included, each as GitHub describes it. A span
/// cut in two can give a run twice.
fn fetch_run_values(
    api: &str,
    tok: &str,
    repo: &str,
    list: &str,
    since: i64,
    until: i64,
) -> Result<Vec<Value>, Fail> {
    let mut out: Vec<Value> = Vec::new();
    let mut todo = vec![(since, until)];
    while let Some((a, b)) = todo.pop() {
        let base = format!(
            "/repos/{}/{}&created={}",
            repo,
            list,
            quote(&format!("{}..{}", stamp_secs(a), stamp_secs(b)))
        );
        let mut page = 1;
        let mut data = get(api, tok, &format!("{}&per_page=100&page=1", base))?;
        let total = data
            .get("total_count")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        if total > 1000.0 && b - a > 60 {
            let mid = a + (b - a) / 2;
            todo.push((a, mid));
            todo.push((mid + 1, b));
            continue;
        }
        loop {
            let items = pyerr::iterate(&pyerr::index(&data, "workflow_runs")?)?;
            let n = items.len();
            out.extend(items);
            if n < 100 {
                break;
            }
            page += 1;
            data = get(api, tok, &format!("{}&per_page=100&page={}", base, page))?;
        }
    }
    Ok(out)
}

pub fn fetch_timeline(
    api: &str,
    tok: &str,
    repo: &str,
    number: u64,
) -> Result<Vec<flow::Event>, Fail> {
    let path = format!("/repos/{}/issues/{}/timeline", repo, number);
    Ok(flow::parse_events(&pages(api, tok, &path, None)?))
}

/// The jobs of one attempt of a run.
pub fn fetch_jobs(
    api: &str,
    tok: &str,
    repo: &str,
    run: u64,
    attempt: u64,
) -> Result<Vec<flow::Job>, Fail> {
    let path = format!(
        "/repos/{}/actions/runs/{}/attempts/{}/jobs",
        repo, run, attempt
    );
    Ok(flow::parse_jobs(&pages(api, tok, &path, Some("jobs"))?))
}

/// How the check runs named `name` ended on one commit.
pub fn fetch_checks(
    api: &str,
    tok: &str,
    repo: &str,
    sha: &str,
    name: &str,
) -> Result<Vec<String>, Fail> {
    let path = format!(
        "/repos/{}/commits/{}/check-runs?check_name={}",
        repo,
        sha,
        quote(name).replace('/', "%2F")
    );
    Ok(pages(api, tok, &path, Some("check_runs"))?
        .iter()
        .filter_map(|c| c.get("conclusion").and_then(Value::as_str))
        .map(str::to_string)
        .collect())
}

/// `--flow`: read GitHub and build the PR flow report.
pub fn flow_report(
    api: &str,
    tok: &str,
    repo: &str,
    since: Time,
    until: Time,
) -> Result<String, Fail> {
    let (s, u) = (since.micros / 1_000_000, until.micros / 1_000_000);
    let inside = |t: i64| s <= t && t < u;
    let pulls = fetch_pull_list(api, tok, repo, s)?;
    // An entry can straddle either end of the window, and its runs with it:
    // read two hours each side (the queue drops an entry after 90 minutes).
    // The report itself counts only the runs created inside the window.
    let edge = 2 * 3600;
    let runs_until = (u + edge).min(pytime::now() / 1_000_000);
    let runs = fetch_queue_runs(api, tok, repo, s - edge, runs_until.max(s))?;
    let mut by_pr: std::collections::HashMap<u64, Vec<&flow::Run>> =
        std::collections::HashMap::new();
    for r in &runs {
        by_pr.entry(r.pr).or_default().push(r);
    }
    let mut read: Vec<(flow::Pull, Vec<flow::Entry>)> = Vec::new();
    let mut ejections = Vec::new();
    let mut check_minutes = Vec::new();
    for (i, pull) in pulls.iter().enumerate() {
        if i % 100 == 0 {
            eprintln!(
                "merge-queue-stats: reading pull request {} of {}",
                i + 1,
                pulls.len()
            );
        }
        let events = fetch_timeline(api, tok, repo, pull.number)?;
        let entries = flow::entries(pull, &events);
        let mine: &[&flow::Run] = by_pr.get(&pull.number).map_or(&[], Vec::as_slice);
        for (at, e) in entries.iter().enumerate() {
            match e.end {
                flow::End::Merged if pull.merged.is_some_and(inside) => {
                    if let Some(m) = flow::group_minutes(&flow::last_group(mine, &entries, at)) {
                        check_minutes.push(m);
                    }
                }
                flow::End::Ejected if inside(e.added) => {
                    let group = flow::last_group(mine, &entries, at);
                    let mut jobs = Vec::new();
                    for r in &group {
                        for attempt in flow::attempts_to_read(r, 4) {
                            jobs.extend(fetch_jobs(api, tok, repo, r.id, attempt)?);
                        }
                    }
                    let then = flow::after(pull, &events, e);
                    let mut verdict = flow::classify(e, &group, &jobs, then, flow::QUEUE_LIMIT_MIN);
                    if let (Some(job), Some(sha)) =
                        (verdict.check.clone(), flow::head_at(&events, e))
                    {
                        verdict = flow::refine(verdict, &fetch_checks(api, tok, repo, &sha, &job)?);
                    }
                    ejections.push(flow::Ejection {
                        pr: pull.number,
                        author: flow::author(&pull.head_ref),
                        at: e.ended.unwrap_or(e.added),
                        verdict,
                        then,
                    });
                }
                _ => {}
            }
        }
        read.push((pull.clone(), entries));
    }
    Ok(flow::report(&flow::Flow {
        repo,
        since: s,
        until: u,
        pulls: &read,
        ejections: &ejections,
        runs: &runs,
        check_minutes: &check_minutes,
    }))
}

/// Releases published since `since`, newest first, each as GitHub describes
/// it. GitHub lists them by the date of the commit they tag, which runs a
/// little ahead of the date they were published, so reading stops at the
/// first page that holds nothing published since `since`.
fn fetch_release_values(api: &str, tok: &str, repo: &str, since: i64) -> Result<Vec<Value>, Fail> {
    let mut out: Vec<Value> = Vec::new();
    let mut page = 1;
    loop {
        let path = format!("/repos/{}/releases?per_page=100&page={}", repo, page);
        let items = pyerr::iterate(&get(api, tok, &path)?)?;
        let n = items.len();
        let published = |v: &Value| {
            v.get("published_at")
                .and_then(Value::as_str)
                .and_then(flow::secs)
        };
        let fresh = items
            .iter()
            .any(|v| published(v).is_some_and(|at| at >= since));
        out.extend(items);
        if !fresh || n < 100 {
            return Ok(out);
        }
        page += 1;
    }
}

/// `--releases`: read GitHub and build the merge-to-installable report.
pub fn releases_report(
    api: &str,
    tok: &str,
    repo: &str,
    since: Time,
    until: Time,
) -> Result<String, Fail> {
    let (s, u) = (since.micros / 1_000_000, until.micros / 1_000_000);
    let releases: Vec<release::Release> = fetch_release_values(api, tok, repo, s)?
        .iter()
        .filter_map(release::parse_release)
        .filter(|r| s <= r.published && r.published < u)
        .collect();
    // A release published at the start of the window had its pull request
    // merge just before it: read a day further back.
    let mut pulls: Vec<release::Pull> = fetch_pull_values(api, tok, repo, s - 86400)?
        .iter()
        .filter_map(release::parse_pull)
        .collect();
    // A change can merge long before the release that carries it. One the
    // list above does not hold is read by itself; a number that is not a
    // pull request (the notes link issues the same way) is left unread.
    let mut known: std::collections::HashSet<u64> = pulls.iter().map(|p| p.number).collect();
    for n in releases.iter().flat_map(|r| r.changes.iter()) {
        if !known.insert(*n) {
            continue;
        }
        match get(api, tok, &format!("/repos/{}/pulls/{}", repo, n)) {
            Ok(v) => pulls.extend(release::parse_pull(&v)),
            Err(Fail::Caught(m)) if m.contains("404") => {}
            Err(e) => return Err(e),
        }
    }
    let sources = release::parse_sources(&get_file(api, tok, repo, release::SOURCES, None)?, repo);
    let list = format!(
        "actions/workflows/{}/runs?status=success",
        release::EXPORT_WORKFLOW
    );
    let now = pytime::now() / 1_000_000;
    let exports: Vec<release::Export> = fetch_run_values(api, tok, repo, &list, s, now.max(s))?
        .iter()
        .filter_map(release::parse_export)
        .collect();
    let mut read: std::collections::HashMap<
        String,
        std::collections::HashMap<String, release::Version>,
    > = std::collections::HashMap::new();
    let mut site = |sha: &str| -> Result<_, Fail> {
        if let Some(seen) = read.get(sha) {
            return Ok(seen.clone());
        }
        let catalog = get_file(api, tok, repo, release::SITE_CATALOG, Some(sha))?;
        let versions = release::listed(&catalog);
        read.insert(sha.to_string(), versions.clone());
        Ok(versions)
    };
    let built = release::traces(&releases, &pulls, &sources, &exports, &mut site)?;
    Ok(release::report(&release::Report {
        repo,
        since: s,
        until: u,
        built: &built,
    }))
}

/// What `--runners` reads when it is not told: about this many runs for
/// runner time, and every job of this many merge groups.
pub const SAMPLE_RUNS: usize = 500;
pub const SAMPLE_GROUPS: usize = 100;

/// How many requests `--runners` keeps in flight. It reads some two thousand
/// pages, the heavy ones several seconds each: one at a time takes an hour.
const WORKERS: usize = 6;

/// `work` on each item, `WORKERS` at a time: the results in the items'
/// order, or the first failure. `what` names the work in the progress line.
fn in_parallel<T: Sync, R: Send>(
    items: &[T],
    what: &str,
    work: impl Fn(&T) -> Result<R, Fail> + Sync,
) -> Result<Vec<R>, Fail> {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let done = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(items.len()) {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::SeqCst);
                if at >= items.len() || failed.load(Ordering::SeqCst) {
                    return;
                }
                if at % 100 == 0 {
                    eprintln!("merge-queue-stats: {} {} of {}", what, at + 1, items.len());
                }
                let got = work(&items[at]);
                if got.is_err() {
                    failed.store(true, Ordering::SeqCst);
                }
                done.lock().unwrap().push((at, got));
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// The longest stretch of the window one worker lists the runs of, in
/// seconds. `fetch_run_values` cuts it further where it holds too many.
const LIST_SPAN: i64 = 6 * 3600;

/// `--runners`: read GitHub and build the runs-and-runners report from the
/// jobs of about `want_runs` runs and of `want_groups` merge groups.
pub fn runners_report(
    api: &str,
    tok: &str,
    repo: &str,
    since: Time,
    until: Time,
    want_runs: usize,
    want_groups: usize,
    budget: usize,
) -> Result<String, Fail> {
    let (s, u) = (since.micros / 1_000_000, until.micros / 1_000_000);
    let inside = |t: i64| s <= t && t < u;
    let end = u.min(pytime::now() / 1_000_000 + 1);
    let mut spans = Vec::new();
    let mut from = s;
    while from < end {
        let to = (from + LIST_SPAN).min(end);
        spans.push((from, to - 1));
        from = to;
    }
    // Pull requests are left out of each run: nothing here reads them, and
    // they are most of what GitHub sends.
    let list = "actions/runs?exclude_pull_requests=true";
    let listed = in_parallel(&spans, "listing workflow runs, span", |(a, b)| {
        if requests() > budget {
            return Err(Fail::Refused(runners::listing_over_budget(
                requests(),
                budget,
            )));
        }
        let values = fetch_run_values(api, tok, repo, list, *a, *b)?;
        Ok(values
            .iter()
            .filter_map(runners::parse_run)
            .collect::<Vec<_>>())
    })?;
    // In id order, each once: the picks must not depend on the order the
    // workers happened to answer in.
    let mut runs: Vec<runners::Run> = listed
        .into_iter()
        .flatten()
        .filter(|r| inside(r.created))
        .collect();
    runs.sort_by_key(|r| r.id);
    runs.dedup_by_key(|r| r.id);
    let merged: Vec<flow::Pull> = fetch_pull_list(api, tok, repo, s)?
        .into_iter()
        .filter(|p| p.merged.is_some_and(inside))
        .collect();
    let by_people = merged
        .iter()
        .filter(|p| flow::author(&p.head_ref) == flow::Author::People)
        .count();
    let seed = runners::seed(repo, s, u);
    let plan = runners::plan(&runs, want_runs, want_groups, seed);
    let ids = plan.to_read(&runs);
    // Before the long part, not in the middle of it: a run that stops for
    // want of requests has spent them and has nothing to show.
    if let Some(why) = runners::over_budget(requests(), ids.len(), budget) {
        return Err(Fail::Refused(why));
    }
    let read = in_parallel(&ids, "reading the jobs of run", |id| {
        let path = format!("/repos/{}/actions/runs/{}/jobs", repo, id);
        Ok(runners::parse_jobs(&pages(api, tok, &path, Some("jobs"))?))
    })?;
    let jobs: std::collections::HashMap<u64, Vec<runners::Job>> =
        ids.iter().copied().zip(read).collect();
    eprintln!("merge-queue-stats: made {} requests to GitHub", requests());
    Ok(runners::report(&runners::Input {
        repo,
        since: s,
        until: u,
        runs: &runs,
        merged: merged.len(),
        by_people,
        plan: &plan,
        jobs: &jobs,
        seed,
    }))
}

pub fn fetch_reverts(
    api: &str,
    tok: &str,
    repo: &str,
    since: Time,
    until: Time,
) -> Result<Vec<String>, Fail> {
    let mut reverts = Vec::new();
    let mut page = 1;
    loop {
        let path = format!(
            "/repos/{}/commits?sha=main&since={}&until={}&per_page=100&page={}",
            repo,
            stamp(since),
            stamp(until),
            page
        );
        let data = call(api, tok, "GET", &path, None)?;
        for c in pyerr::iterate(&data)? {
            let message = pyerr::index(&pyerr::index(&c, "commit")?, "message")?;
            if pyerr::as_str(&message, "startswith")?.starts_with("Revert ") {
                reverts.push(pystr::first_line(pyerr::as_str(&message, "splitlines")?));
            }
        }
        if pyerr::len(&data)? < 100 {
            return Ok(reverts);
        }
        page += 1;
    }
}

/// `token()`: GH_TOKEN, GITHUB_TOKEN, else `gh auth token`, else "".
pub fn token() -> Result<String, Crash> {
    for name in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(v) = std::env::var(name) {
            if !v.is_empty() {
                return Ok(v);
            }
        }
    }
    match Command::new("gh").args(["auth", "token"]).output() {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8(out.stdout).map_err(|_| {
                Crash::new("UnicodeDecodeError", "'utf-8' codec can't decode gh output")
            })?;
            Ok(pystr::strip(&text).to_string())
        }
        _ => Ok(String::new()),
    }
}

fn parser(prog: String) -> Parser {
    Parser {
        prog,
        description: Some("How is main's merge queue doing over a window of days?".into()),
        opts: vec![
            Opt::help(),
            Opt {
                strings: vec!["--since"],
                dest: "since",
                kind: Kind::Value,
                help: Some("UTC date or datetime, e.g. 2026-10-05".into()),
                required: true,
            },
            Opt {
                strings: vec!["--until"],
                dest: "until",
                kind: Kind::Value,
                help: Some("UTC date or datetime (default: now)".into()),
                required: false,
            },
            Opt {
                strings: vec!["--repo"],
                dest: "repo",
                kind: Kind::Value,
                help: None,
                required: false,
            },
            Opt {
                strings: vec!["--flow"],
                dest: "flow",
                kind: Kind::Flag,
                help: Some(
                    "report where each pull request's time went and why the queue ejected \
                     the ones it did (REST only, about one request per pull request)"
                        .into(),
                ),
                required: false,
            },
            Opt {
                strings: vec!["--releases"],
                dest: "releases",
                kind: Kind::Flag,
                help: Some(
                    "report how long a merged change takes to become installable, for each \
                     product (REST only, about 120 requests for two weeks)"
                        .into(),
                ),
                required: false,
            },
            Opt {
                strings: vec!["--runners"],
                dest: "runners",
                kind: Kind::Flag,
                help: Some(
                    "report workflow runs per merged pull request, how long jobs wait \
                     for a runner, and runner time (REST only, about 2,200 requests for \
                     two weeks, a few at a time)"
                        .into(),
                ),
                required: false,
            },
            Opt {
                strings: vec!["--groups"],
                dest: "groups",
                kind: Kind::Value,
                help: Some(
                    "with --runners: how many merge groups to read every job of \
                     (default: 100)"
                        .into(),
                ),
                required: false,
            },
            Opt {
                strings: vec!["--requests"],
                dest: "requests",
                kind: Kind::Value,
                help: Some(
                    "with --runners: the most requests to GitHub the run may make \
                     (default: 4000). A token is allowed 5,000 to 15,000 an hour for \
                     everything it does"
                        .into(),
                ),
                required: false,
            },
            Opt {
                strings: vec!["--sample"],
                dest: "sample",
                kind: Kind::Value,
                help: Some(
                    "with --runners: about how many runs to read the jobs of for runner \
                     time (default: 500)"
                        .into(),
                ),
                required: false,
            },
        ],
    }
}

fn prog_name(argv0: &str) -> String {
    match argv0.rfind('/') {
        Some(i) => argv0[i + 1..].to_string(),
        None => argv0.to_string(),
    }
}

fn crash(c: &Crash) -> i32 {
    let _ = std::io::stdout().flush();
    eprint!("{}", c.traceback());
    1
}

/// `main()`: the exit code, having printed what the script prints.
pub fn run(argv: &[String]) -> i32 {
    let prog = prog_name(
        argv.first()
            .map(String::as_str)
            .unwrap_or("merge_queue_stats.py"),
    );
    let p = parser(prog);
    let convert = |dest: &str, value: &str| -> Result<(), &'static str> {
        if dest == "since" || dest == "until" {
            stats::day(value).map(|_| ()).map_err(|_| "day")
        } else if dest == "groups" || dest == "sample" || dest == "requests" {
            value.parse::<usize>().map(|_| ()).map_err(|_| "int")
        } else {
            Ok(())
        }
    };
    let values = match p.parse(&argv[1.min(argv.len())..], &convert) {
        Ok(v) => v,
        Err(exit) => {
            print!("{}", exit.stdout);
            eprint!("{}", exit.stderr);
            return exit.code;
        }
    };
    let since = stats::day(values.value("since").unwrap()).unwrap();
    let until = match values.value("until") {
        Some(u) => stats::day(u).unwrap(),
        None => Time::utc(pytime::now()),
    };
    let repo = values
        .value("repo")
        .unwrap_or("VitruvianSoftware/vitruvian-core")
        .to_string();
    let api = std::env::var("GITHUB_API_URL").unwrap_or_else(|_| DEFAULT_API.to_string());
    let tok = match token() {
        Ok(t) => t,
        Err(c) => return crash(&c),
    };
    if tok.is_empty() {
        eprintln!("merge-queue-stats: no token (GH_TOKEN, GITHUB_TOKEN or gh auth token)");
        return 2;
    }
    if values.flag("flow") || values.flag("releases") || values.flag("runners") {
        let size = |dest: &str, default: usize| {
            let given = values.value(dest).and_then(|v| v.parse().ok());
            given.unwrap_or(default)
        };
        let made = if values.flag("flow") {
            flow_report(&api, &tok, &repo, since, until)
        } else if values.flag("releases") {
            releases_report(&api, &tok, &repo, since, until)
        } else {
            let (runs, groups) = (size("sample", SAMPLE_RUNS), size("groups", SAMPLE_GROUPS));
            let budget = size("requests", runners::MAX_REQUESTS);
            runners_report(&api, &tok, &repo, since, until, runs, groups, budget)
        };
        return match made {
            Ok(text) => {
                print!("{}", text);
                0
            }
            Err(Fail::Caught(m)) => {
                eprintln!("merge-queue-stats: could not read GitHub: {}", m);
                if m.contains("HTTP Error 403") {
                    eprintln!(
                        "merge-queue-stats: GitHub answers 403 when the token may not read \
                         this, and when the token's hourly allowance of requests is spent"
                    );
                }
                2
            }
            Err(Fail::Refused(m)) => {
                eprintln!("merge-queue-stats: {}", m);
                2
            }
            Err(Fail::Crash(c)) => crash(&c),
        };
    }
    let fetched = fetch_pulls(&api, &tok, &repo, since, until).and_then(|pulls| {
        let runs = fetch_runs(&api, &tok, &repo, since, until)?;
        let reverts = fetch_reverts(&api, &tok, &repo, since, until)?;
        Ok((pulls, runs, reverts))
    });
    let (pulls, runs, reverts) = match fetched {
        Ok(t) => t,
        Err(Fail::Caught(m)) | Err(Fail::Refused(m)) => {
            eprintln!("merge-queue-stats: could not read GitHub: {}", m);
            return 2;
        }
        Err(Fail::Crash(c)) => return crash(&c),
    };
    match stats::report(&repo, since, until, &pulls, &runs, &reverts) {
        Ok(text) => {
            print!("{}", text);
            0
        }
        Err(c) => crash(&c),
    }
}
