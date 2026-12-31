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

//! Re-run the failed jobs of a pull-request run once, when every one of them
//! failed because of the infrastructure (`infra.rs`).
//!
//! It is the button "Re-run failed jobs", pressed for the person: the same run,
//! the same commit, every check still required. It is pressed only when:
//!
//! - the run ended `failure` and is still on its first attempt (MAX_RERUNS, 1):
//!   an outage that outlasts one retry needs a person;
//! - at least one job failed because of the infrastructure, none for another
//!   reason, and none was stopped while it ran (its own time limit, which the
//!   change may have caused, or a person);
//! - the PR is open and its head is still the commit the run tested, and no
//!   newer run of the same workflow exists for that commit. CI keeps one run
//!   per PR and cancels the older, so re-running an old run would cancel the
//!   run of the newer commit.

use crate::{env, env_num, gh, judge_run, notice, Judged};

fn warn(msg: &str) -> i32 {
    println!("::warning title=Failed jobs not re-run::{msg}");
    0
}

/// The run as GitHub reports it now, not as it was when the event was sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub status: String,
    pub conclusion: String,
    pub attempt: u64,
    pub head: String,
    pub workflow: String,
    /// The open PR it tested; None once that PR is closed.
    pub pr: Option<u64>,
    pub name: String,
}

/// `status \t conclusion \t attempt \t head \t workflow id \t pr \t name`.
pub fn parse_run(row: &str) -> Option<Run> {
    let f: Vec<&str> = row.trim_end_matches('\n').splitn(7, '\t').collect();
    if f.len() != 7 || f[3].is_empty() || f[4].is_empty() {
        return None;
    }
    Some(Run {
        status: f[0].into(),
        conclusion: f[1].into(),
        attempt: f[2].parse().ok()?,
        head: f[3].into(),
        workflow: f[4].into(),
        pr: match f[5] {
            "" => None,
            n => Some(n.parse().ok()?),
        },
        name: f[6].into(),
    })
}

/// Why the run must be left alone before anything is judged.
pub fn refuse(run: &Run, max: u64) -> Option<String> {
    if run.status != "completed" {
        return Some(format!("is {} again", run.status));
    }
    if run.conclusion != "failure" {
        return Some(format!("ended {}", run.conclusion));
    }
    (run.attempt > max).then(|| format!("was already re-run {} time(s)", run.attempt - 1))
}

pub fn run() -> i32 {
    let (Some(repo), Some(id)) = (env("REPO"), env("RUN_ID")) else {
        eprintln!("REPO and RUN_ID must be set");
        return 1;
    };
    let row = match gh(&[
        "api",
        &format!("repos/{repo}/actions/runs/{id}"),
        "--jq",
        r#""\(.status)\t\(.conclusion // "")\t\(.run_attempt)\t\(.head_sha)\t\(.workflow_id)\t\(.pull_requests[0].number // "")\t\(.name)""#,
    ]) {
        Ok(t) => t,
        Err(e) => return warn(&format!("could not read run {id}: {e}")),
    };
    let Some(run) = parse_run(&row) else {
        return warn(&format!("unreadable run row: {row}"));
    };
    let what = format!("{} run {id}", run.name);
    if let Some(why) = refuse(&run, env_num("MAX_RERUNS", 1)) {
        notice(&format!("{what} {why}; leaving it as it is."));
        return 0;
    }
    let Some(pr) = run.pr else {
        notice(&format!("{what} has no open pull request; nothing to do."));
        return 0;
    };

    let mut judged = Judged::default();
    if let Err(e) = judge_run(&repo, &id, &run.name, &mut judged) {
        return warn(&format!("#{pr}: {e}"));
    }
    if let Some(real) = &judged.real {
        notice(&format!(
            "#{pr}: {real}: a real failure, so nothing is re-run."
        ));
        return 0;
    }
    if judged.infra.is_empty() {
        notice(&format!(
            "#{pr}: no job failed because of the infrastructure; nothing to do."
        ));
        return 0;
    }
    if let Some(job) = judged.stopped.first() {
        notice(&format!(
            "#{pr}: {job} was stopped while it ran, so nothing is re-run."
        ));
        return 0;
    }

    // Last, so that nothing has time to change before the re-run.
    let now = match gh(&[
        "api",
        &format!("repos/{repo}/pulls/{pr}"),
        "--jq",
        r#""\(.state)\t\(.head.sha)""#,
    ]) {
        Ok(t) => t,
        Err(e) => return warn(&format!("#{pr}: could not read the PR: {e}")),
    };
    if now.trim_end() != format!("open\t{}", run.head) {
        notice(&format!(
            "#{pr} is closed or has new commits; leaving {what} as it is."
        ));
        return 0;
    }
    let ids = match gh(&[
        "api",
        &format!(
            "repos/{repo}/actions/workflows/{}/runs?head_sha={}&event=pull_request&per_page=100",
            run.workflow, run.head
        ),
        "--jq",
        ".workflow_runs[].id",
    ]) {
        Ok(t) => t,
        Err(e) => return warn(&format!("#{pr}: could not look for a newer run: {e}")),
    };
    // Run ids only grow, and this run is on its own list.
    let newest = ids
        .lines()
        .filter_map(|l| l.trim().parse::<u64>().ok())
        .max();
    if newest.map(|n| n.to_string()) != Some(id.clone()) {
        notice(&format!(
            "#{pr}: {what} is not the newest {} run on its commit; leaving it as it is.",
            run.name
        ));
        return 0;
    }
    if let Err(e) = gh(&[
        "api",
        "-X",
        "POST",
        &format!("repos/{repo}/actions/runs/{id}/rerun-failed-jobs"),
    ]) {
        return warn(&format!(
            "#{pr}: could not re-run the failed jobs of {what}: {e}"
        ));
    }
    println!(
        "::notice title=Failed jobs re-run::#{pr}: {what}, after an infrastructure failure: {}",
        judged.infra.join(", ")
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_rows() {
        let r = parse_run("completed\tfailure\t1\tabc\t77\t6995\tCI\n").unwrap();
        assert_eq!((r.pr, r.attempt, r.name.as_str()), (Some(6995), 1, "CI"));
        let closed = parse_run("completed\tfailure\t1\tabc\t77\t\tCI").unwrap();
        assert_eq!(closed.pr, None);
        assert_eq!(parse_run("completed\tfailure\t1\tabc\t77\tCI"), None);
        assert_eq!(parse_run("completed\tfailure\tx\tabc\t77\t1\tCI"), None);
        assert_eq!(parse_run("completed\tfailure\t1\t\t77\t1\tCI"), None);
        assert_eq!(parse_run("completed\tfailure\t1\tabc\t77\tnull\tCI"), None);
    }

    #[test]
    fn refusals() {
        let run = |s: &str| parse_run(&format!("{s}\tabc\t77\t1\tCI")).unwrap();
        assert_eq!(refuse(&run("completed\tfailure\t1"), 1), None);
        assert!(refuse(&run("completed\tfailure\t2"), 1)
            .unwrap()
            .contains("already re-run 1"));
        assert_eq!(refuse(&run("completed\tfailure\t2"), 2), None);
        assert!(refuse(&run("in_progress\t\t1"), 1)
            .unwrap()
            .contains("in_progress"));
        assert!(refuse(&run("completed\tcancelled\t1"), 1)
            .unwrap()
            .contains("cancelled"));
        assert!(refuse(&run("completed\tsuccess\t1"), 1).is_some());
    }
}
