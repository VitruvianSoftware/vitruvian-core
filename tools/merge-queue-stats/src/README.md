# Src

## Overview
Component package providing implementation for `tools/merge-queue-stats/src`.

## Interface
- `[flow.rs:parse_pull]`, `[flow.rs:parse_events]`, `[flow.rs:parse_run]`, `[flow.rs:parse_jobs]`: GitHub's REST JSON into the report's own types
- `[flow.rs:entries]`: a pull request's trips through the queue, and how each ended
- `[flow.rs:last_group]`: the runs of the last merge group built for one entry
- `[flow.rs:classify]`, `[flow.rs:refine]`: why the queue ejected an entry
- `[flow.rs:report]`: the Markdown `--flow` prints
- `[lib.rs:flow_report]`: reads GitHub and builds that report
- `[release.rs:parse_release]`, `[release.rs:parse_pull]`, `[release.rs:parse_sources]`, `[release.rs:parse_export]`, `[release.rs:listed]`: GitHub's REST JSON and the catalog's files into the release report's own types
- `[release.rs:changes]`: the pull requests a release's notes name
- `[release.rs:exported]`: when the website holding a merge was exported
- `[release.rs:traces]`: each release, from its changes to the moment it could be installed
- `[release.rs:report]`: the Markdown `--releases` prints
- `[lib.rs:releases_report]`: reads GitHub and builds that report
- `[runners.rs:parse_run]`, `[runners.rs:parse_jobs]`: GitHub's REST JSON into the runners report's own types
- `[runners.rs:pool]`, `[runners.rs:took]`: which runners a job asked for, and whether one took it
- `[runners.rs:plan]`: which runs and merge groups to read the jobs of, seeded from the repository and the window
- `[runners.rs:estimate]`, `[runners.rs:weighted_percentile]`, `[runners.rs:p90_range]`: the sample weighted back to every run, with its range
- `[runners.rs:report]`: the Markdown `--runners` prints
- `[lib.rs:runners_report]`: reads GitHub and builds that report
- `[http.rs:Error]`
- `[http.rs:Request]`
- `[http.rs:send]`
- `[lib.rs:DEFAULT_API]`
- `[lib.rs:QUERY]`
- `[lib.rs:Fail]`
- `[lib.rs:fetch_pulls]`
- `[lib.rs:fetch_runs]`

## Invariants
- [http.rs:375]: `assert!(matches!(get("ftp://x"), Err(Error::Value(_))));`
- [http.rs:378]: `Err(Error::Url(m)) => assert!(m.starts_with("<urlopen error [Errno "), "{}", m),`
- [http.rs:379]: `other => panic!("{:?}", other),`
- [stats.rs:449]: `let Value::Arr(runs) = runs else { panic!() };`
- [stats.rs:459]: `assert!(out.contains("| PRs merged through the queue | 1 (0.1/day) |"));`
- [stats.rs:460]: `assert!(out.contains("median 10.0 min, p90 10.0 min"));`

## Side Effects
- [http.rs:22]: `//! request, a JSON body or none, the response body back. `http://` URLs (a`
- [http.rs:24]: `//! socket; `https://` goes through curl, since the standard library has no`
- [http.rs:25]: `//! TLS. Errors read as urllib's do: `HTTP Error 404: Not Found` for a status`
- [lib.rs:26]: `pub mod http;`
- [lib.rs:43]: `pub const QUERY: &str = "`
- [lib.rs:44]: `query($q: String!, $after: String) {`

## Verification
- Run: `bazel test //tools/merge-queue-stats:merge_queue_stats_lib_test`
