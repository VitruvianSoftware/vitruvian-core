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

//! The shapes are real ones from this repository in December 2026. The run
//! followed most often is Presubmit run 48405787495, for the merge group of
//! pull request 6233 on 9 December: its Mac jobs waited up to 48 minutes, and
//! one was cancelled without ever getting a runner.

use super::*;
use crate::json::loads;

const REPO: &str = "VitruvianSoftware/vitruvian-core";
const GROUP: &str = "gh-readonly-queue/main/pr-6233-4a999ea73a217fa57677e63ea5c0f4520c4f8689";

fn t(clock: &str) -> i64 {
    secs(&format!("2026-12-09T{}Z", clock)).unwrap()
}

fn run(id: u64, workflow: &str, event: &str, conclusion: &str, minutes: i64) -> Run {
    Run {
        id,
        workflow: workflow.into(),
        event: event.into(),
        conclusion: conclusion.into(),
        branch: if event == "merge_group" {
            GROUP
        } else {
            "main"
        }
        .into(),
        created: t("21:09:04"),
        started: t("21:09:04"),
        updated: t("21:09:04") + 60 * minutes,
        attempts: 1,
    }
}

/// A job of the Presubmit run: created, started and done at these clocks.
fn job(labels: &str, group: &str, conclusion: &str, clocks: [&str; 3]) -> Job {
    Job {
        conclusion: conclusion.into(),
        labels: vec![labels.to_string()],
        group: group.into(),
        created: Some(t(clocks[0])),
        started: Some(t(clocks[1])),
        completed: Some(t(clocks[2])),
    }
}

/// `plan/affected-units` on the homelab runners: waited 3.8 min, ran 1.67.
fn homelab() -> Job {
    job(
        "vitruvian-queue",
        "Default",
        "success",
        ["21:09:05", "21:12:53", "21:14:33"],
    )
}

/// `remote-boot` on a hosted Linux runner: waited 1.5 min, ran 5.1.
fn hosted() -> Job {
    job(
        "ubuntu-26.04",
        "GitHub Actions",
        "success",
        ["21:14:34", "21:16:04", "21:21:10"],
    )
}

/// `vitruvian-courier-engine-macos`: waited 20.58 min for a Mac, ran 11.72.
fn mac() -> Job {
    job(
        "xcode-27",
        "GitHub Actions",
        "success",
        ["21:14:34", "21:35:09", "21:46:52"],
    )
}

/// `vitruvian-courier-app-macos`: cancelled with the run after 48.27 minutes
/// in which no Mac runner took it. GitHub gives its start as its creation.
fn starved() -> Job {
    job(
        "xcode-27",
        "",
        "cancelled",
        ["21:14:34", "21:14:34", "22:02:50"],
    )
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

const LINUX: Pool = Pool {
    os: Os::Linux,
    hosted: true,
};
const HOMELAB: Pool = Pool {
    os: Os::Linux,
    hosted: false,
};
const MAC: Pool = Pool {
    os: Os::Mac,
    hosted: true,
};

// ----------------------------------------------------------------- parsing

#[test]
fn a_run_is_read_as_github_lists_it() {
    let v = loads(
        r#"{"id": 46940122005, "name": "Presubmit", "event": "merge_group",
            "status": "completed", "conclusion": "success", "run_attempt": 2,
            "head_branch": "gh-readonly-queue/main/pr-5715-360e92293a8fa5daa8e58b6bf623153fc416cae1",
            "created_at": "2026-12-02T18:26:34Z", "run_started_at": "2026-12-02T19:51:01Z",
            "updated_at": "2026-12-02T19:56:34Z"}"#,
    )
    .unwrap();
    let r = parse_run(&v).unwrap();
    assert_eq!(r.id, 46940122005);
    assert_eq!(
        (r.workflow.as_str(), r.event.as_str()),
        ("Presubmit", "merge_group")
    );
    assert_eq!(r.attempts, 2);
    assert!(r
        .branch
        .ends_with("pr-5715-360e92293a8fa5daa8e58b6bf623153fc416cae1"));
    // Wall-clock is the last attempt's: 5.55 minutes, not the 90 since it
    // was first created.
    assert!(close(r.wall(), 5.55));
    assert!(!r.skipped());
}

#[test]
fn a_run_with_no_creation_time_is_not_a_run() {
    assert_eq!(
        parse_run(&loads(r#"{"id": 1, "name": "CI"}"#).unwrap()),
        None
    );
}

#[test]
fn a_run_still_under_way_has_no_conclusion_and_is_not_skipped() {
    let v = loads(
        r#"{"id": 7, "name": "CI", "event": "push", "conclusion": null,
            "created_at": "2026-12-02T18:26:34Z", "updated_at": "2026-12-02T18:27:34Z"}"#,
    )
    .unwrap();
    let r = parse_run(&v).unwrap();
    assert_eq!(r.conclusion, "");
    assert!(!r.skipped());
    // No start given: its creation stands in.
    assert_eq!(r.started, r.created);
    assert_eq!(r.attempts, 1);
}

#[test]
fn wall_clock_is_capped_and_never_nothing() {
    let parked = run(1, "Deploy", "push", "success", 60 * 26);
    assert_eq!(parked.wall(), WALL_CAP_MIN);
    let instant = run(2, "Label", "pull_request", "success", 0);
    assert_eq!(instant.wall(), 0.05);
}

#[test]
fn jobs_are_read_as_github_lists_them() {
    let v = loads(
        r#"[{"name": "vitruvian-courier-app-macos", "status": "completed",
             "conclusion": "cancelled", "created_at": "2026-12-09T21:14:34Z",
             "started_at": "2026-12-09T21:14:34Z", "completed_at": "2026-12-09T22:02:50Z",
             "labels": ["xcode-27"], "runner_group_name": ""},
            {"name": "plan/rdeps-map", "status": "completed", "conclusion": "skipped",
             "created_at": "2026-12-09T21:09:05Z", "started_at": "2026-12-09T21:09:05Z",
             "completed_at": "2026-12-09T21:09:05Z", "labels": ["ubuntu-26.04"],
             "runner_group_name": null},
            {"name": "queued", "status": "queued", "conclusion": null,
             "created_at": "2026-12-09T21:09:05Z", "started_at": "2026-12-09T21:09:05Z",
             "completed_at": null, "labels": ["self-hosted", "vitruvian-queue"],
             "runner_group_name": null}]"#,
    )
    .unwrap();
    let jobs = parse_jobs(v.as_arr().unwrap());
    assert_eq!(jobs[0], starved());
    assert_eq!(jobs[1].group, "");
    assert_eq!(jobs[1].conclusion, "skipped");
    assert_eq!(jobs[2].completed, None);
    assert_eq!(jobs[2].labels, vec!["self-hosted", "vitruvian-queue"]);
}

#[test]
fn labels_name_the_pool() {
    let of = |labels: &[&str]| pool(&labels.iter().map(|l| l.to_string()).collect::<Vec<_>>());
    assert_eq!(of(&["vitruvian-queue"]), HOMELAB);
    assert_eq!(of(&["self-hosted", "vitruvian-queue"]), HOMELAB);
    assert_eq!(of(&["vitruvian-queue-light"]), HOMELAB);
    assert_eq!(of(&["self-hosted", "vitruvian-queue-light"]), HOMELAB);
    assert_eq!(of(&["ubuntu-26.04"]), LINUX);
    assert_eq!(of(&["ubuntu-latest"]), LINUX);
    assert_eq!(of(&["xcode-27"]), MAC);
    assert_eq!(of(&["macos-15"]), MAC);
    assert_eq!(of(&["macOS-latest"]), MAC);
    let own_mac = Pool {
        os: Os::Mac,
        hosted: false,
    };
    assert_eq!(of(&["self-hosted", "macOS", "ARM64"]), own_mac);
    // A hosted image name beside `self-hosted` is still the repository's own.
    assert_eq!(of(&["self-hosted", "ubuntu-26.04"]), HOMELAB);
    let windows = Pool {
        os: Os::Windows,
        hosted: true,
    };
    assert_eq!(of(&["windows-2025"]), windows);
    assert_eq!(of(&[]), HOMELAB);
}

#[test]
fn only_hosted_runners_have_a_list_price() {
    assert_eq!(LINUX.list_price(), Some(0.006));
    assert_eq!(MAC.list_price(), Some(0.062));
    assert_eq!(HOMELAB.list_price(), None);
    assert_eq!(MAC.words(), "hosted Mac");
    assert_eq!(HOMELAB.words(), "self-hosted Linux");
}

// ------------------------------------------------------------------- took

#[test]
fn a_job_a_runner_took_waited_then_ran() {
    let Some(Took::Ran { wait, ran }) = took(&mac()) else {
        panic!()
    };
    assert!(close(wait, 20.0 + 35.0 / 60.0));
    assert!(close(ran, 11.0 + 43.0 / 60.0));
}

#[test]
fn a_job_cancelled_with_no_runner_never_ran() {
    // Read as a job that ran, this one would add 48 minutes of Mac time
    // that no Mac ever spent.
    assert_eq!(
        took(&starved()),
        Some(Took::Never {
            waited: 48.0 + 16.0 / 60.0
        })
    );
    // GitHub gives the runner group as null as often as empty: `parse_jobs`
    // reads both as empty.
}

#[test]
fn a_job_cancelled_while_it_ran_did_run() {
    // `vitruvian-atrium-macos`: 47.47 minutes for a Mac, cancelled 52
    // seconds into its run.
    let j = job(
        "xcode-27",
        "GitHub Actions",
        "cancelled",
        ["21:14:34", "22:02:02", "22:02:54"],
    );
    let Some(Took::Ran { wait, ran }) = took(&j) else {
        panic!()
    };
    assert!(close(wait, 47.0 + 28.0 / 60.0));
    assert!(close(ran, 52.0 / 60.0));
}

#[test]
fn a_job_that_asked_for_no_runner_took_nothing() {
    let skipped = job(
        "ubuntu-26.04",
        "",
        "skipped",
        ["21:09:05", "21:09:05", "21:09:05"],
    );
    assert_eq!(took(&skipped), None);
    let mut grouped = hosted();
    grouped.conclusion = "skipped".into();
    assert_eq!(took(&grouped), None);
    // `delivery-drift verdict`: a check GitHub lists as a job, with no
    // labels, no runner and no duration. It did not starve.
    let verdict = Job {
        conclusion: "success".into(),
        created: Some(t("21:00:00")),
        started: Some(t("21:00:00")),
        completed: Some(t("21:00:00")),
        ..Job::default()
    };
    assert_eq!(took(&verdict), None);
    let mut under_way = hosted();
    under_way.completed = None;
    assert_eq!(took(&under_way), None);
}

#[test]
fn a_clock_that_runs_backwards_is_no_time() {
    // GitHub stamps some cancelled jobs as done a second before they were
    // created.
    let j = job(
        "ubuntu-26.04",
        "",
        "cancelled",
        ["21:09:05", "21:09:05", "21:09:04"],
    );
    assert_eq!(took(&j), Some(Took::Never { waited: 0.0 }));
}

#[test]
fn a_tally_keeps_waits_time_and_the_jobs_no_runner_took_apart() {
    let instant = job(
        "vitruvian-queue",
        "",
        "cancelled",
        ["21:09:05", "21:09:05", "21:09:05"],
    );
    let jobs = [homelab(), hosted(), mac(), mac(), starved(), instant];
    let tally = Tally::of(&jobs);
    assert_eq!(tally.taken(), 4);
    assert_eq!(tally.waits[&MAC].len(), 2);
    assert!(close(tally.ran[&MAC], 2.0 * (11.0 + 43.0 / 60.0)));
    assert!(close(tally.ran[&HOMELAB], 100.0 / 60.0));
    assert!(close(
        tally.minutes(),
        100.0 / 60.0 + 5.1 + 2.0 * (11.0 + 43.0 / 60.0)
    ));
    // Both cancelled jobs are kept, but only the one that had waited long
    // counts against its pool.
    assert_eq!(tally.never[&HOMELAB], vec![0.0]);
    let gave_up: Vec<(&Pool, &f64)> = tally.gave_up().collect();
    assert_eq!(gave_up.len(), 1);
    assert_eq!(*gave_up[0].0, MAC);
    assert!(close(*gave_up[0].1, 48.0 + 16.0 / 60.0));
}

#[test]
fn a_wait_of_exactly_the_limit_is_not_long() {
    let at_limit = job(
        "xcode-27",
        "",
        "cancelled",
        ["21:00:00", "21:00:00", "21:05:00"],
    );
    assert_eq!(Tally::of(&[at_limit]).gave_up().count(), 0);
    let past = job(
        "xcode-27",
        "",
        "cancelled",
        ["21:00:00", "21:00:00", "21:05:01"],
    );
    assert_eq!(Tally::of(&[past]).gave_up().count(), 1);
}

// ----------------------------------------------------------------- chance

#[test]
fn splitmix64_gives_its_published_numbers() {
    // The reference implementation's first outputs for these seeds.
    let mut zero = Rng::new(0);
    assert_eq!(zero.next(), 0xE220_A839_7B1D_CDAF);
    assert_eq!(zero.next(), 0x6E78_9E6A_A1B9_65F4);
    assert_eq!(zero.next(), 0x06C4_5D18_8009_454F);
    let mut other = Rng::new(1234567);
    assert_eq!(other.next(), 6457827717110365317);
    assert_eq!(other.next(), 3203168211198807973);
    assert_eq!(other.next(), 9817491932198370423);
}

#[test]
fn fnv1a_gives_its_published_numbers() {
    assert_eq!(fnv1a(b""), 0xCBF2_9CE4_8422_2325);
    assert_eq!(fnv1a(b"a"), 0xAF63_DC4C_8601_EC8C);
    assert_eq!(fnv1a(b"foobar"), 0x8594_4171_F739_67E8);
}

#[test]
fn the_seed_is_the_question() {
    let asked = seed(REPO, 100, 200);
    assert_eq!(asked, seed("vitruviansoftware/Vitruvian-Core", 100, 200));
    assert_ne!(asked, seed(REPO, 100, 201));
    assert_ne!(asked, seed(REPO, 99, 200));
    assert_ne!(asked, seed("VitruvianSoftware/other", 100, 200));
}

#[test]
fn the_sampler_agrees_with_a_second_implementation() {
    // The same generator, hash and pick written again in Python
    // (scratch, 16 December 2026) gave these for the two weeks from
    // 2 December 2026.
    let asked = seed(REPO, 1_796_169_600, 1_797_379_200);
    assert_eq!(asked, 5638032315785471867);
    assert_eq!(Rng::new(42).pick(10, 4), [3, 2, 4, 5]);
    assert_eq!(Rng::new(asked).pick(1101, 5), [366, 821, 178, 224, 932]);
    let mut rng = Rng::new(7);
    let drawn: Vec<usize> = (0..8).map(|_| rng.below(6)).collect();
    assert_eq!(drawn, [3, 0, 0, 3, 4, 3, 4, 0]);
}

#[test]
fn a_pick_is_different_numbers_below_the_limit() {
    let mut rng = Rng::new(42);
    for n in [1usize, 2, 7, 100] {
        for k in [0usize, 1, 5, 100, 250] {
            let mut got = rng.pick(n, k);
            assert_eq!(got.len(), k.min(n));
            assert!(got.iter().all(|x| *x < n));
            got.sort_unstable();
            got.dedup();
            assert_eq!(got.len(), k.min(n), "a number was picked twice");
        }
    }
    assert_eq!(rng.pick(0, 5), Vec::<usize>::new());
    assert_eq!(Rng::new(9).pick(50, 10), Rng::new(9).pick(50, 10));
    assert_ne!(Rng::new(9).pick(50, 10), Rng::new(10).pick(50, 10));
}

#[test]
fn every_number_below_the_limit_is_as_likely() {
    let mut rng = Rng::new(7);
    let mut seen = [0usize; 6];
    for _ in 0..60_000 {
        seen[rng.below(6)] += 1;
    }
    // 10,000 each, give or take chance: 4 standard deviations is 365.
    assert!(
        seen.iter().all(|n| (9_600..10_400).contains(n)),
        "{:?}",
        seen
    );
    // And every member of a set is as likely to be picked.
    let mut picked = [0usize; 10];
    for _ in 0..20_000 {
        for at in rng.pick(10, 3) {
            picked[at] += 1;
        }
    }
    assert!(
        picked.iter().all(|n| (5_700..6_300).contains(n)),
        "{:?}",
        picked
    );
}

// ------------------------------------------------------------------- plan

/// A window with one heavy workflow, two light ones and a skipped crowd:
/// 40 Presubmit runs of 30 minutes, 30 Label runs and 30 Stale runs of
/// seconds, and 200 Queue requeue runs that ended as skipped.
fn window() -> Vec<Run> {
    let mut runs = Vec::new();
    for n in 0..40 {
        runs.push(run(1000 + n, "Presubmit", "pull_request", "success", 30));
    }
    for n in 0..30 {
        runs.push(run(2000 + n, "Label", "pull_request", "success", 0));
        runs.push(run(3000 + n, "Stale", "schedule", "success", 0));
    }
    for n in 0..200 {
        runs.push(run(4000 + n, "Queue requeue", "workflow_run", "skipped", 0));
    }
    runs.sort_by_key(|r| r.id);
    runs
}

#[test]
fn runs_are_sampled_by_workflow_in_proportion_to_wall_clock() {
    let runs = window();
    let got = strata(&runs, 20, &mut Rng::new(1));
    let names: Vec<&str> = got.iter().map(|s| s.name.as_str()).collect();
    // Presubmit holds 1,200 of the window's 1,203 minutes, so it alone is
    // within the 95% that get a stratum each. The light workflows are
    // pooled by what started them; the skipped runs are in no stratum.
    assert_eq!(
        names,
        [
            "Presubmit (pull_request)",
            "other (pull_request)",
            "other (schedule)"
        ]
    );
    assert_eq!(got[0].all.len(), 40);
    assert_eq!(got[0].picked.len(), 20);
    // The light strata earn no pick by their weight, and get the minimum.
    assert_eq!((got[1].all.len(), got[1].picked.len()), (30, MIN_PICK));
    assert_eq!((got[2].all.len(), got[2].picked.len()), (30, MIN_PICK));
    for s in &got {
        assert!(s.picked.iter().all(|at| s.all.contains(at)));
        assert!(s.all.iter().all(|at| !runs[*at].skipped()));
        let mut once = s.picked.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), s.picked.len());
    }
    assert_eq!(strata(&runs, 20, &mut Rng::new(1)), got);
}

#[test]
fn a_stratum_smaller_than_the_minimum_is_read_whole() {
    let runs = vec![
        run(1, "Presubmit", "push", "success", 30),
        run(2, "Presubmit", "push", "success", 30),
    ];
    let got = strata(&runs, 500, &mut Rng::new(1));
    assert_eq!(got.len(), 1);
    let mut picked = got[0].picked.clone();
    picked.sort_unstable();
    assert_eq!(picked, [0, 1]);
}

#[test]
fn a_window_with_no_run_that_started_a_job_has_no_strata() {
    assert_eq!(strata(&[], 500, &mut Rng::new(1)), []);
    let skipped = vec![run(1, "Queue requeue", "workflow_run", "skipped", 0)];
    assert_eq!(strata(&skipped, 500, &mut Rng::new(1)), []);
}

fn queue_run(id: u64, workflow: &str, pr: u64, conclusion: &str) -> Run {
    Run {
        branch: format!("gh-readonly-queue/main/pr-{}-abc", pr),
        ..run(id, workflow, "merge_group", conclusion, 20)
    }
}

#[test]
fn merge_groups_are_the_queue_runs_of_one_branch() {
    let runs = vec![
        queue_run(1, "Presubmit", 6233, "success"),
        run(2, "Presubmit", "pull_request", "success", 20),
        queue_run(3, "CI", 6233, "success"),
        queue_run(4, "CI", 6240, "success"),
    ];
    assert_eq!(
        groups(&runs),
        [
            ("gh-readonly-queue/main/pr-6233-abc".to_string(), vec![0, 2]),
            ("gh-readonly-queue/main/pr-6240-abc".to_string(), vec![3]),
        ]
    );
}

#[test]
fn the_plan_reads_each_run_once_and_no_skipped_one() {
    let mut runs = Vec::new();
    for pr in 0..10u64 {
        runs.push(queue_run(100 + 2 * pr, "Presubmit", 6000 + pr, "success"));
        runs.push(queue_run(
            101 + 2 * pr,
            "Queue requeue",
            6000 + pr,
            "skipped",
        ));
    }
    let made = plan(&runs, 500, 4, seed(REPO, 1, 2));
    assert_eq!(made.built, 10);
    assert_eq!(made.groups.len(), 4);
    // Groups keep every run they built, skipped or not: that is what one
    // queue entry starts.
    assert!(made.groups.iter().all(|g| g.1.len() == 2));
    let ids = made.to_read(&runs);
    // All ten Presubmit runs are in the one stratum, read whole; the four
    // picked groups add none that are not already there, and no skipped run.
    assert_eq!(ids, (0..10).map(|pr| 100 + 2 * pr).collect::<Vec<u64>>());
    assert_eq!(plan(&runs, 500, 4, seed(REPO, 1, 2)), made);
    assert_ne!(plan(&runs, 500, 4, seed(REPO, 1, 3)).groups, made.groups);
}

#[test]
fn every_run_of_a_picked_group_is_read_whatever_the_strata_picked() {
    // 40 merge groups of one Presubmit run each. Asked for no runs, the one
    // stratum still reads its minimum of three; the five groups picked
    // must be read whole on top of that.
    let mut runs = Vec::new();
    for pr in 0..40u64 {
        runs.push(queue_run(pr, "Presubmit", 6000 + pr, "success"));
    }
    let made = plan(&runs, 0, 5, 123);
    assert_eq!(made.strata[0].picked.len(), MIN_PICK);
    let ids = made.to_read(&runs);
    for (_, group) in &made.groups {
        assert!(group.iter().all(|at| ids.contains(&runs[*at].id)));
    }
    assert!(ids.len() > MIN_PICK && ids.len() <= MIN_PICK + 5);
}

#[test]
fn picked_groups_come_in_branch_order() {
    let mut runs = Vec::new();
    for pr in 0..40u64 {
        runs.push(queue_run(pr, "Presubmit", 6000 + pr, "success"));
    }
    let made = plan(&runs, 0, 12, 77);
    let names: Vec<&str> = made.groups.iter().map(|g| g.0.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    assert_eq!(names.len(), 12);
}

#[test]
fn asking_for_more_groups_than_there_are_reads_them_all() {
    let runs = vec![
        queue_run(1, "Presubmit", 6233, "success"),
        queue_run(2, "Presubmit", 6240, "success"),
    ];
    let made = plan(&runs, 0, 100, 5);
    assert_eq!((made.built, made.groups.len()), (2, 2));
}

// -------------------------------------------------------------- estimates

fn stratum(all: usize, picked: &[usize]) -> Stratum {
    Stratum {
        name: "s".into(),
        all: (0..all).collect(),
        picked: picked.to_vec(),
    }
}

#[test]
fn a_stratum_read_whole_is_known_exactly() {
    let e = estimate(&[stratum(3, &[0, 1, 2])], &|at| [5.0, 7.0, 30.0][at]);
    assert_eq!(e.total, 42.0);
    assert_eq!(e.half, 0.0);
}

#[test]
fn a_sampled_stratum_scales_its_mean_and_carries_a_range() {
    // 3 of 10 runs read: 1, 2 and 3 minutes. Mean 2, so 20 for the ten.
    // Spread 1, so the variance is 10^2 * 1/3 * (1 - 3/10) = 23.33.
    let e = estimate(&[stratum(10, &[0, 1, 2])], &|at| [1.0, 2.0, 3.0][at]);
    assert!(close(e.total, 20.0));
    assert!(close(e.half, 1.96 * (70.0f64 / 3.0).sqrt()));
}

#[test]
fn strata_add_up_and_one_pick_has_no_spread_to_tell() {
    let a = stratum(10, &[0, 1, 2]);
    let b = Stratum {
        name: "b".into(),
        all: (3..7).collect(),
        picked: vec![3],
    };
    let e = estimate(&[a, b], &|at| [1.0, 2.0, 3.0, 50.0][at]);
    assert!(close(e.total, 20.0 + 4.0 * 50.0));
    assert!(close(e.half, 1.96 * (70.0f64 / 3.0).sqrt()));
    assert_eq!(
        estimate(&[stratum(10, &[])], &|_| 1.0),
        Estimate {
            total: 0.0,
            half: 0.0
        }
    );
}

#[test]
fn equal_weights_give_the_nearest_rank_percentile() {
    for n in 1..60usize {
        let values: Vec<f64> = (0..n).map(|x| ((x * 37) % 101) as f64).collect();
        let pairs: Vec<(f64, f64)> = values.iter().map(|v| (*v, 2.5)).collect();
        for f in [0.05, 0.5, 0.9, 0.95] {
            assert_eq!(
                weighted_percentile(&pairs, f),
                percentile(&values, f),
                "n {} f {}",
                n,
                f
            );
        }
    }
    assert_eq!(weighted_percentile(&[], 0.9), None);
}

#[test]
fn a_heavier_job_counts_for_more() {
    // One job that stands for 90 others, and ten that stand for themselves.
    let mut pairs = vec![(1.0, 90.0)];
    pairs.extend((0..10).map(|n| (10.0 + n as f64, 1.0)));
    assert_eq!(weighted_percentile(&pairs, 0.5), Some(1.0));
    assert_eq!(weighted_percentile(&pairs, 0.9), Some(1.0));
    assert_eq!(weighted_percentile(&pairs, 0.95), Some(14.0));
    assert_eq!(weighted_percentile(&pairs, 1.0), Some(19.0));
}

fn unit(waits: &[f64]) -> Unit {
    Unit {
        weight: 1.0,
        waits: waits.to_vec(),
    }
}

#[test]
fn a_range_needs_two_units_that_hold_a_wait() {
    let mut rng = Rng::new(1);
    assert_eq!(p90_range(&[], &mut rng), None);
    assert_eq!(p90_range(&[vec![unit(&[1.0, 2.0])]], &mut rng), None);
    assert_eq!(p90_range(&[vec![unit(&[1.0]), unit(&[])]], &mut rng), None);
    assert!(p90_range(&[vec![unit(&[1.0]), unit(&[2.0])]], &mut rng).is_some());
}

#[test]
fn units_that_agree_leave_no_range() {
    let same = vec![unit(&[3.0, 3.0]), unit(&[3.0]), unit(&[3.0, 3.0, 3.0])];
    assert_eq!(p90_range(&[same], &mut Rng::new(1)), Some((3.0, 3.0)));
}

#[test]
fn the_range_is_as_wide_as_the_groups_disagree() {
    // 42 merge groups whose ten jobs waited a minute each, and 8 whose
    // jobs waited half an hour: 16% of all jobs, so the p90 is 30. Redrawn,
    // the slow groups are a tenth of the draw or less about one time in
    // six, and the p90 is then a minute.
    let mut units: Vec<Unit> = (0..42).map(|_| unit(&[1.0; 10])).collect();
    units.extend((0..8).map(|_| unit(&[30.0; 10])));
    let waits: Vec<f64> = units.iter().flat_map(|u| u.waits.clone()).collect();
    assert_eq!(percentile(&waits, 0.9), Some(30.0));
    for seed in [3, 4, 5] {
        let got = p90_range(&[units.clone()], &mut Rng::new(seed));
        assert_eq!(got, Some((1.0, 30.0)));
        // Had every job been drawn by itself the range would be nothing:
        // of 500 jobs, 16% slow, a draw never holds under a tenth.
        let alone: Vec<Unit> = waits.iter().map(|w| unit(&[*w])).collect();
        assert_eq!(p90_range(&[alone], &mut Rng::new(seed)), Some((30.0, 30.0)));
    }
}

#[test]
fn the_range_agrees_with_a_second_implementation() {
    // The Python rewrite's answers for these units and seeds.
    let weighted = |weight: f64, waits: &[f64]| Unit {
        weight,
        waits: waits.to_vec(),
    };
    let two = [
        vec![unit(&[1.0, 2.0, 3.0]), unit(&[10.0]), unit(&[4.0, 5.0])],
        vec![weighted(3.0, &[7.0, 8.0]), weighted(3.0, &[0.5])],
    ];
    assert_eq!(p90_range(&two, &mut Rng::new(99)), Some((4.0, 10.0)));
    let one = [vec![
        unit(&[1.0, 2.0, 3.0]),
        unit(&[10.0]),
        unit(&[4.0, 5.0]),
        unit(&[]),
        unit(&[6.0, 0.25]),
    ]];
    assert_eq!(p90_range(&one, &mut Rng::new(5)), Some((5.0, 10.0)));
}

#[test]
fn a_stratum_is_redrawn_from_itself_only() {
    // One stratum of fast runs that stand for many, one of slow runs that
    // stand for few. However the redraw falls, the fast runs keep 98% of
    // the weight, so the p90 stays with them.
    let fast: Vec<Unit> = (0..5)
        .map(|n| Unit {
            weight: 100.0,
            waits: vec![1.0 + n as f64 / 10.0],
        })
        .collect();
    let slow: Vec<Unit> = (0..5)
        .map(|_| Unit {
            weight: 2.0,
            waits: vec![60.0],
        })
        .collect();
    let (low, high) = p90_range(&[fast, slow], &mut Rng::new(11)).unwrap();
    assert!((1.0..=1.4).contains(&low) && (1.0..=1.4).contains(&high));
}

// ----------------------------------------------------------------- budget

#[test]
fn a_read_that_fits_the_budget_goes_ahead() {
    assert_eq!(over_budget(770, 1411, MAX_REQUESTS), None);
    assert_eq!(over_budget(1000, 3000, 4000), None);
    assert_eq!(over_budget(0, 0, 0), None);
}

#[test]
fn a_read_past_the_budget_is_refused_before_it_starts() {
    // 16 December 2026: every merge group of two weeks, asked for without a
    // thought for the 15,000 requests an hour the token was allowed.
    let why = over_budget(770, 10_410, MAX_REQUESTS).unwrap();
    assert!(why.starts_with(
        "reading the jobs of 10,410 runs would bring this run to about 11,180 requests to \
         GitHub, and it may make 4,000."
    ));
    assert!(why.ends_with("Read fewer with --groups and --sample, or allow more with --requests."));
    assert!(over_budget(1000, 3001, 4000).is_some());
    // Allowed more, it goes ahead.
    assert_eq!(over_budget(770, 10_410, 12_000), None);
}

#[test]
fn a_listing_past_the_budget_says_what_to_do() {
    let why = listing_over_budget(4_012, 4_000);
    assert!(why.starts_with(
        "listing the window's workflow runs has taken 4,012 requests to GitHub, and this \
         run may make 4,000."
    ));
    assert!(why.ends_with("Ask for a shorter window, or allow more with --requests."));
}

// ----------------------------------------------------------------- report

#[test]
fn a_count_out_of_a_total_gets_its_commas_and_its_share() {
    assert_eq!(out_of(54, 100), "54 of 100 (54.0%)");
    assert_eq!(out_of(560, 1101), "560 of 1,101 (50.9%)");
    assert_eq!(out_of(1200, 2400), "1,200 of 2,400 (50.0%)");
    assert_eq!(out_of(0, 0), "0 of 0 (–)");
}

#[test]
fn whole_numbers_get_their_commas() {
    assert_eq!(whole(0.0), "0");
    assert_eq!(whole(999.4), "999");
    assert_eq!(whole(999.5), "1,000");
    assert_eq!(whole(66959.0), "66,959");
    assert_eq!(whole(1234567.0), "1,234,567");
    assert_eq!(whole(-3.0), "0");
}

#[test]
fn an_operating_system_with_two_pools_gets_a_row_for_each() {
    let pools: BTreeSet<Pool> = [LINUX, HOMELAB, MAC].into_iter().collect();
    let names: Vec<String> = rows(&pools).iter().map(Of::words).collect();
    assert_eq!(
        names,
        ["Linux", "Linux, self-hosted", "Linux, hosted", "Mac"]
    );
    let one: BTreeSet<Pool> = [LINUX].into_iter().collect();
    assert_eq!(rows(&one), [Of::Os(Os::Linux)]);
}

/// A small window: two merge groups of one Presubmit and one skipped Queue
/// requeue run each, two Presubmit runs on pull requests, and one Label run.
/// Everything is read, so every figure is exact.
fn small() -> (Vec<Run>, HashMap<u64, Vec<Job>>) {
    let runs = vec![
        queue_run(1, "Presubmit", 6233, "cancelled"),
        queue_run(2, "Queue requeue", 6233, "skipped"),
        queue_run(3, "Presubmit", 6240, "success"),
        queue_run(4, "Queue requeue", 6240, "skipped"),
        run(5, "Presubmit", "pull_request", "success", 30),
        Run {
            attempts: 2,
            ..run(6, "Presubmit", "pull_request", "success", 30)
        },
        run(7, "Label", "pull_request", "success", 0),
    ];
    let mut jobs = HashMap::new();
    jobs.insert(1, vec![homelab(), hosted(), mac(), starved()]);
    jobs.insert(3, vec![homelab(), hosted(), hosted()]);
    jobs.insert(5, vec![hosted(), mac()]);
    jobs.insert(6, vec![hosted()]);
    jobs.insert(7, vec![hosted()]);
    (runs, jobs)
}

fn printed(runs: &[Run], jobs: &HashMap<u64, Vec<Job>>, merged: usize, people: usize) -> String {
    let asked = seed(REPO, t("00:00:00"), t("00:00:00") + 86400);
    let made = plan(runs, 500, 100, asked);
    report(&Input {
        repo: REPO,
        since: t("00:00:00"),
        until: t("00:00:00") + 86400,
        runs,
        merged,
        by_people: people,
        plan: &made,
        jobs,
        seed: asked,
    })
}

#[test]
fn the_report_counts_runs_exactly() {
    let (runs, jobs) = small();
    let out = printed(&runs, &jobs, 2, 1);
    assert!(out.starts_with(
        "### Runs and runners, VitruvianSoftware/vitruvian-core, 2026-12-09 00:00 to \
         2026-12-10 00:00 UTC\n"
    ));
    assert!(out.contains("**Workflow runs:** 7 created in the window, every one counted"));
    assert!(out.contains("| Per merged pull request | 3.5 (2 merged) |"));
    assert!(out.contains("| Per merge by people and agents | 7.0 (1 merged) |"));
    assert!(out.contains("| Ended as skipped, so no job ran | 2 (28.6%) |"));
    assert!(out.contains("| Re-run at least once | 1 (14.3%) |"));
    assert!(out.contains("| `merge_group` | 4 | 2.0 | 2 (50.0%) |"));
    assert!(out.contains("| `pull_request` | 3 | 1.5 | 0 (0.0%) |"));
    assert!(out.contains("| Presubmit | 4 | 2.0 | 0 (0.0%) |"));
    assert!(out.contains("| Queue requeue | 2 | 1.0 | 2 (100.0%) |"));
    // Busiest first, not by name: four Presubmit runs, two Queue requeue,
    // one Label.
    let at = |row: &str| out.find(row).unwrap();
    assert!(at("| `merge_group` |") < at("| `pull_request` |"));
    assert!(at("| Presubmit |") < at("| Queue requeue |"));
    assert!(at("| Queue requeue |") < at("| Label |"));
}

#[test]
fn the_report_describes_one_queue_entry() {
    let (runs, jobs) = small();
    let out = printed(&runs, &jobs, 2, 1);
    assert!(out.contains("**One queue entry:** every job of all 2 merge groups built"));
    assert!(out.contains("| Workflow runs | median 2, p90 2 |"));
    // Three jobs a runner took in each group; the starved Mac job is none.
    assert!(out.contains("| Jobs a runner took | median 3, p90 3, mean 3.0 |"));
    assert!(out.contains("| of them on self-hosted Linux runners | mean 1.0 |"));
    assert!(out.contains("| of them on hosted Linux runners | mean 1.5 |"));
    assert!(out.contains("| of them on hosted Mac runners | mean 0.5 |"));
    assert!(out.contains("| Asked for a Mac runner | 1 of 2 (50.0%) |"));
    assert!(out.contains(
        "| Had a job cancelled after more than 5 minutes with no runner | 1 of 2 (50.0%) |"
    ));
}

#[test]
fn the_report_gives_queue_waits_by_runner() {
    let (runs, jobs) = small();
    let out = printed(&runs, &jobs, 2, 1);
    // Linux in the two groups: homelab 3.8 and 3.8, hosted 1.5 three times.
    // Both groups were read, so the p90 is the window's own.
    assert!(out.contains("| Linux | 5 | 1.5 min | 3.8 min | every group read | 40.0% | 0.0% | 0 |"));
    assert!(out.contains(
        "| Linux, self-hosted | 2 | 3.8 min | 3.8 min | every group read | 100.0% | 0.0% | 0 |"
    ));
    assert!(out.contains(
        "| Linux, hosted | 3 | 1.5 min | 1.5 min | every group read | 0.0% | 0.0% | 0 |"
    ));
    // One Mac job ran, after 20.6 minutes; one more gave up after 48.
    assert!(
        out.contains("| Mac | 1 | 20.6 min | 20.6 min | every group read | 100.0% | 100.0% | 1 |")
    );
    // Waited 3.8 + 3.8 + 1.5 * 3 + 20.58 = 32.68; ran 1.67 * 2 + 5.1 * 3 +
    // 11.72 = 30.35.
    assert!(out.contains(
        "These jobs waited 33 minutes for a runner and ran for 30: 1.08 minutes of waiting \
         for each minute of work. The jobs cancelled after more than 5 minutes with no \
         runner had waited another 48 minutes."
    ));
}

#[test]
fn a_queue_range_narrows_with_the_share_of_groups_read() {
    let range = Some((4.0, 20.0));
    // A few of very many: the redraw's own range, near enough.
    assert_eq!(narrowed(range, Some(10.0), 1, 10_000), "4.0 and 20.0 min");
    // Three quarters read: half of it is left, about the p90.
    assert_eq!(narrowed(range, Some(10.0), 75, 100), "7.0 and 15.0 min");
    assert_eq!(narrowed(range, Some(10.0), 100, 100), "every group read");
    assert_eq!(narrowed(None, Some(10.0), 1, 100), "\u{2013}");
    assert_eq!(narrowed(range, None, 1, 100), "\u{2013}");
}

#[test]
fn a_sample_of_merge_groups_says_so_and_carries_a_range() {
    // Ten merge groups of one Presubmit run each; three are read.
    let mut runs = Vec::new();
    let mut jobs = HashMap::new();
    for pr in 0..10u64 {
        runs.push(queue_run(pr, "Presubmit", 6000 + pr, "success"));
        jobs.insert(pr, vec![homelab(), hosted(), mac()]);
    }
    let asked = seed(REPO, 1, 2);
    let made = plan(&runs, 500, 3, asked);
    let out = report(&Input {
        repo: REPO,
        since: 1,
        until: 2,
        runs: &runs,
        merged: 10,
        by_people: 5,
        plan: &made,
        jobs: &jobs,
        seed: asked,
    });
    assert!(out.contains(
        "**One queue entry:** every job of 3 of the 10 merge groups built, picked at random"
    ));
    assert!(out.contains("| Asked for a Mac runner | 3 of 3 (100.0%) |"));
    assert!(
        out.contains("| Mac | 3 | 20.6 min | 20.6 min | 20.6 and 20.6 min | 100.0% | 100.0% | 0 |")
    );
}

#[test]
fn a_wait_of_exactly_a_limit_is_not_over_it() {
    let waited = |until: &str| {
        job(
            "ubuntu-26.04",
            "GitHub Actions",
            "success",
            ["21:00:00", until, "21:30:00"],
        )
    };
    let runs = vec![queue_run(1, "Presubmit", 6233, "success")];
    let mut jobs = HashMap::new();
    jobs.insert(1, vec![waited("21:02:00"), waited("21:05:00")]);
    let out = printed(&runs, &jobs, 1, 1);
    // Two minutes is not over 2, and five is over 2 but not over 5.
    assert!(out.contains("| Linux | 2 | 2.0 min | 5.0 min | every group read | 50.0% | 0.0% | 0 |"));
}

#[test]
fn only_the_busiest_workflows_are_named() {
    let mut runs = Vec::new();
    for w in 0..(TOP_WORKFLOWS as u64 + 2) {
        for n in 0..=w {
            runs.push(run(
                100 * w + n,
                &format!("W{:02}", w),
                "push",
                "success",
                1,
            ));
        }
    }
    let out = printed(&runs, &HashMap::new(), 1, 1);
    // W11 started 12 times and W02 three; W01 and W00 are not named.
    assert!(out.contains("| W11 | 12 | 12.0 | 0 (0.0%) |"));
    assert!(out.contains("| W02 | 3 | 3.0 | 0 (0.0%) |"));
    assert!(!out.contains("| W01 |"));
    assert!(!out.contains("| W00 |"));
}

#[test]
fn a_mac_job_that_never_ran_still_asked_for_a_mac() {
    // One merge group whose only Mac job gave up after 48 minutes, and one
    // whose homelab job was cancelled two minutes in, before a runner came.
    let soon = job(
        "vitruvian-queue",
        "",
        "cancelled",
        ["21:00:00", "21:00:00", "21:02:00"],
    );
    let runs = vec![
        queue_run(1, "Presubmit", 6233, "cancelled"),
        queue_run(2, "Presubmit", 6240, "cancelled"),
    ];
    let mut jobs = HashMap::new();
    jobs.insert(1, vec![hosted(), starved()]);
    jobs.insert(2, vec![hosted(), soon]);
    let out = printed(&runs, &jobs, 1, 1);
    assert!(out.contains("| Asked for a Mac runner | 1 of 2 (50.0%) |"));
    assert!(out.contains(
        "| Had a job cancelled after more than 5 minutes with no runner | 1 of 2 (50.0%) |"
    ));
    // A pool no job ran in still gets its row, for the job that gave up.
    assert!(out.contains(
        "| Mac | 0 | \u{2013} | \u{2013} | every group read | \u{2013} | \u{2013} | 1 |"
    ));
    assert!(out.contains(
        "| Linux, self-hosted | 0 | \u{2013} | \u{2013} | every group read | \u{2013} | \u{2013} | 0 |"
    ));
    // The two-minute wait is not long: it is in no count and no total.
    assert!(out.contains("with no runner had waited another 48 minutes."));
}

#[test]
fn each_run_read_stands_for_its_stratum() {
    // 40 Presubmit runs of half an hour, one homelab job each, and 400
    // Label runs of seconds, one hosted job each. Asked for 4 runs, the
    // plan reads 4 Presubmit runs (each stands for 10) and the minimum 3
    // Label runs (each stands for 133).
    let mut runs = Vec::new();
    let mut jobs = HashMap::new();
    for id in 0..40u64 {
        runs.push(run(id, "Presubmit", "pull_request", "success", 30));
        jobs.insert(id, vec![homelab()]);
    }
    for id in 1000..1400u64 {
        runs.push(run(id, "Label", "pull_request", "success", 0));
        jobs.insert(id, vec![hosted()]);
    }
    let asked = seed(REPO, 1, 2);
    let made = plan(&runs, 4, 100, asked);
    let sizes: Vec<(usize, usize)> = made
        .strata
        .iter()
        .map(|s| (s.all.len(), s.picked.len()))
        .collect();
    assert_eq!(sizes, [(40, 4), (400, 3)]);
    let out = report(&Input {
        repo: REPO,
        since: 1,
        until: 2,
        runs: &runs,
        merged: 10,
        by_people: 10,
        plan: &made,
        jobs: &jobs,
        seed: asked,
    });
    // Seven waits read: 3.8 minutes four times, 1.5 three times. Unweighted
    // the median would be 3.8; the 400 Label runs outweigh the 40.
    assert!(out.contains("| Linux | every run | 7 | 1.5 min | 1.5 min | "));
    assert!(out.contains("| hosted Linux | 2,040 | \u{b1}0% | 204.0 | 204.0 | $12 |"));
    assert!(out.contains("| self-hosted Linux | 67 | \u{b1}0% | 6.7 | 6.7 | \u{2013} |"));
    assert!(
        out.contains("| Jobs a runner took | about 440 (\u{b1}0%), 44.0 per merged pull request |")
    );
}

#[test]
fn the_report_adds_up_runner_time() {
    let (runs, jobs) = small();
    let out = printed(&runs, &jobs, 2, 1);
    assert!(out.contains(
        "**Runner wait, every run:** the jobs of 5 runs, sampled from the 5 that did not end \
         as skipped and weighted back to all of them"
    ));
    assert!(out.contains("| Linux | every run | 8 | 1.5 min | 3.8 min | "));
    assert!(out.contains("| Mac | every run | 2 | 20.6 min | 20.6 min | "));
    // Hosted Linux: six jobs of 5.1 minutes. Mac: two of 11.72. Homelab:
    // two of 1.67. Everything was read, so nothing is left to chance.
    assert!(out.contains("| hosted Linux | 31 | \u{b1}0% | 15.3 | 30.6 | $0 |"));
    assert!(out.contains("| hosted Mac | 23 | \u{b1}0% | 11.7 | 23.4 | $1 |"));
    assert!(out.contains("| self-hosted Linux | 3 | \u{b1}0% | 1.7 | 3.3 | \u{2013} |"));
    assert!(out.contains("| All runners | 57 | \u{b1}0% | 28.7 | 57.4 | $2 |"));
    // The runners that worked longest come first.
    let at = |row: &str| out.find(row).unwrap();
    assert!(at("| hosted Linux | 31 |") < at("| hosted Mac | 23 |"));
    assert!(at("| hosted Mac | 23 |") < at("| self-hosted Linux | 3 |"));
    assert!(
        out.contains("| Jobs a runner took | about 10 (\u{b1}0%), 5.0 per merged pull request |")
    );
    // 30.6 * 0.006 + 23.43 * 0.062 = 1.6365.
    assert!(out.contains("| List price of the hosted minutes | $2 (\u{b1}0%) |"));
    assert!(out.contains("| List price per merged pull request | $0.82 |"));
    assert!(out.contains("| List price per merge by people and agents | $1.64 |"));
    // The starved Mac job's 48 minutes are in no runner time: the merge
    // groups ran 2 * 1.67 + 3 * 5.1 + 11.72 = 30.35 minutes.
    assert!(out.contains("| `merge_group` | 30 | \u{b1}0% | 52.9% |"));
    assert!(out.contains("| `pull_request` | 27 | \u{b1}0% | 47.1% |"));
}

#[test]
fn a_trigger_gets_a_wait_row_once_enough_of_its_jobs_were_read() {
    let mut runs = Vec::new();
    let mut jobs = HashMap::new();
    for id in 0..MIN_JOBS as u64 {
        runs.push(run(id, "Presubmit", "pull_request", "success", 30));
        jobs.insert(id, vec![hosted()]);
    }
    for id in 100..(99 + MIN_JOBS as u64) {
        runs.push(run(id, "CI", "push", "success", 30));
        jobs.insert(id, vec![hosted()]);
    }
    let out = printed(&runs, &jobs, 1, 1);
    assert!(out.contains("| Linux | every run | 59 | 1.5 min | 1.5 min | 1.5 and 1.5 min |"));
    assert!(out.contains("| Linux | `pull_request` | 30 | 1.5 min | 1.5 min | 1.5 and 1.5 min |"));
    assert!(!out.contains("| Linux | `push` |"));
}

#[test]
fn a_sample_is_weighted_back_to_every_run() {
    // 40 Presubmit runs of one 5.1-minute hosted job each, 10 of them read.
    let mut runs = Vec::new();
    let mut jobs = HashMap::new();
    for id in 0..40u64 {
        runs.push(run(id, "Presubmit", "pull_request", "success", 30));
        jobs.insert(id, vec![hosted()]);
    }
    let asked = seed(REPO, 1, 2);
    let made = plan(&runs, 10, 100, asked);
    assert_eq!(made.strata[0].picked.len(), 10);
    let read: HashMap<u64, Vec<Job>> = made
        .to_read(&runs)
        .into_iter()
        .map(|id| (id, jobs[&id].clone()))
        .collect();
    assert_eq!(read.len(), 10);
    let out = report(&Input {
        repo: REPO,
        since: 1,
        until: 2,
        runs: &runs,
        merged: 4,
        by_people: 2,
        plan: &made,
        jobs: &read,
        seed: asked,
    });
    assert!(out.contains("the jobs of 10 runs, sampled from the 40 that did not end as skipped"));
    // 40 * 5.1 = 204 minutes, though only 51 were read. Every run read
    // agrees, so the range is nothing.
    assert!(out.contains("| hosted Linux | 204 | \u{b1}0% | 51.0 | 102.0 | $1 |"));
    assert!(
        out.contains("| Jobs a runner took | about 40 (\u{b1}0%), 10.0 per merged pull request |")
    );
    assert!(out.contains("**One queue entry:** no merge group was built in this window"));
}

#[test]
fn a_window_with_nothing_in_it_still_prints() {
    let out = printed(&[], &HashMap::new(), 0, 0);
    assert!(out.contains("**Workflow runs:** 0 created in the window"));
    assert!(out.contains("| Per merged pull request | \u{2013} (0 merged) |"));
    assert!(out.contains("| Ended as skipped, so no job ran | 0 (\u{2013}) |"));
    assert!(out.contains("**One queue entry:** no merge group was built in this window"));
    assert!(out.contains("**Runner time:** no run started a job in this window"));
    assert!(out.contains("**How to read this**"));
}

#[test]
fn a_run_whose_jobs_were_not_read_adds_nothing_and_does_not_crash() {
    let (runs, mut jobs) = small();
    jobs.remove(&5);
    let out = printed(&runs, &jobs, 2, 1);
    assert!(
        out.contains("| Jobs a runner took | about 8 (\u{b1}0%), 4.0 per merged pull request |")
    );
}
