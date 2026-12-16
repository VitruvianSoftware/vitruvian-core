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

//! vrelay's own diagnostics through the relay, read only.

use super::*;
use crate::rules::{Decision, Guard, Rules, DEFAULT_RULES};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(20)
}

fn yes() -> StillWanted {
    Arc::new(|| true)
}

fn jobs() -> Jobs {
    Jobs::new(Arc::new(crate::state::now_unix), "/bin/sh".into())
}

/// Jobs on a clock the test moves.
fn jobs_at(t: Arc<AtomicU64>) -> Jobs {
    Jobs::new(Arc::new(move || t.load(Ordering::SeqCst)), "/bin/sh".into())
}

fn head(out: &BridgeOutput) -> Value {
    serde_json::from_str(out.content[0]["text"].as_str().unwrap()).unwrap()
}

fn body(out: &BridgeOutput) -> String {
    out.content[1]["text"].as_str().unwrap().to_string()
}

async fn start(j: &Jobs, command: &str, wait: u64) -> BridgeOutput {
    j.run(
        START,
        &json!({"command": command, "wait_seconds": wait}),
        soon(),
        yes(),
    )
    .await
    .unwrap()
}

async fn output(j: &Jobs, id: &str, offset: u64, wait: u64) -> BridgeOutput {
    j.run(
        OUTPUT,
        &json!({"job_id": id, "offset": offset, "wait_seconds": wait}),
        soon(),
        yes(),
    )
    .await
    .unwrap()
}

/// Waits (polling job_output) until the job is no longer running.
async fn ended(j: &Jobs, id: &str) -> Value {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let h = head(&output(j, id, 0, 1).await);
        if h["state"] != "running" {
            return h;
        }
        assert!(Instant::now() < end, "job {id} never ended: {h}");
    }
}

/// The tools beside the job tools: none, and every call answers "inner".
struct NoTools;

impl Tools for NoTools {
    async fn list(&self) -> Vec<ToolDef> {
        Vec::new()
    }
    async fn call(&self, _: &str, _: Value, _: Instant, _: StillWanted) -> Option<BridgeOutput> {
        Some(BridgeOutput::error("inner"))
    }
}

fn pid_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

// ---- The rules decide a job tool as its desktop-commander twin ----

fn guarded_rules() -> Rules {
    guarded_rules_with(|_| {})
}

/// The defaults, changed by `edit` before the guard (and so the folder
/// limit) is set.
fn guarded_rules_with(edit: impl FnOnce(&mut Rules)) -> Rules {
    let mut r: Rules = toml::from_str(DEFAULT_RULES).unwrap();
    edit(&mut r);
    let home = PathBuf::from("/Users/someone");
    r.set_guard(Guard::with_roots(
        &home,
        &home,
        &[home.join("Library/Application Support/vrelay")],
    ));
    r
}

/// Every rule set worth checking, by name.
fn rule_sets() -> Vec<(&'static str, Rules)> {
    let base = guarded_rules();
    let mut out = vec![("defaults", base.clone())];
    let mut r = base.clone();
    r.prompts = crate::rules::Prompts::Off;
    out.push(("prompts off", r));
    let mut r = base.clone();
    r.no_prompt_commands = vec!["git status".into(), "ls".into()];
    out.push(("no_prompt_commands", r));
    let mut r = base.clone();
    r.no_prompt.push("start_process".into());
    r.no_prompt.push("read_process_output".into());
    out.push(("twins in no_prompt", r));
    // Naming the job tools themselves allows nothing.
    let mut r = base.clone();
    r.no_prompt.extend(TOOLS.iter().map(|t| t.to_string()));
    out.push(("job tools in no_prompt", r));
    let mut r = base.clone();
    r.hidden.extend(
        [
            "start_process",
            "read_process_output",
            "list_sessions",
            "force_terminate",
        ]
        .map(String::from),
    );
    out.push(("twins hidden", r));
    let mut r = base.clone();
    r.paused = true;
    out.push(("paused", r));
    out.push((
        "folders limited",
        guarded_rules_with(|r| r.allowed_folders = vec!["~/work".into()]),
    ));
    out
}

fn arg_sets() -> Vec<Value> {
    vec![
        json!({"command": "git status -s"}),
        json!({"command": "git push"}),
        json!({"command": "ls; rm -rf ~"}),
        json!({"command": "ls", "shell": "/bin/bash"}),
        json!({"command": "cat '/Users/someone/Library/Application Support/vrelay/tokens.json'"}),
        json!({"command": "cat ~/Library/Application\\ Support/vrelay/x"}),
        json!({"command": "ls /Users/someone/Library/Application"}),
        json!({"job_id": "j_0011223344556677"}),
        json!({}),
    ]
}

#[test]
fn every_job_tool_is_decided_exactly_as_its_twin() {
    for (name, rules) in rule_sets() {
        for tool in TOOLS {
            let t = twin(tool).unwrap();
            for args in arg_sets() {
                assert_eq!(
                    rules.decide(tool, &args),
                    rules.decide(t, &args),
                    "{name}: {tool} vs {t} with {args}"
                );
                assert_eq!(
                    rules.session_key(tool, &args),
                    rules.session_key(t, &args),
                    "{name}: session key of {tool} with {args}"
                );
            }
        }
    }
}

#[test]
fn a_job_start_is_never_easier_than_start_process() {
    let rules = guarded_rules();
    // Defaults: a terminal command asks first, as a job too.
    assert_eq!(
        rules.decide(START, &json!({"command": "ls"})),
        Decision::AskFirst
    );
    // Listing job_start in no_prompt does not let it run unasked.
    let mut r = rules.clone();
    r.no_prompt.push(START.into());
    assert_eq!(
        r.decide(START, &json!({"command": "ls"})),
        Decision::AskFirst
    );
    // A command naming vrelay's own folders never matches no_prompt_commands.
    let mut r = rules;
    r.no_prompt_commands = vec!["cat".into()];
    assert_eq!(
        r.decide(
            START,
            &json!({"command": "cat /Users/someone/Library/Application/x"})
        ),
        Decision::RunCommand
    );
    assert_eq!(
        r.decide(
            START,
            &json!({"command": "cat '/Users/someone/Library/Application Support/vrelay/k'"})
        ),
        Decision::AskFirst
    );
}

#[test]
fn hiding_the_twin_or_the_job_tool_hides_it() {
    let defs = tool_defs();
    let mut r = guarded_rules();
    assert_eq!(r.visible(&defs).len(), TOOLS.len());
    r.hidden.push("start_process".into());
    let names: Vec<String> = r.visible(&defs).into_iter().map(|t| t.name).collect();
    assert!(!names.contains(&START.to_string()), "{names:?}");
    assert!(matches!(
        r.decide(START, &json!({"command": "ls"})),
        Decision::Refuse(_)
    ));
    let mut r = guarded_rules();
    r.hidden.push(CANCEL.into());
    assert!(r.is_hidden(CANCEL));
    assert!(matches!(
        r.decide(CANCEL, &json!({"job_id": "j_1"})),
        Decision::Refuse(_)
    ));
    // ...and only that one.
    assert!(!r.is_hidden(START));
}

#[test]
fn allow_for_session_covers_a_program_either_way() {
    let mut r = guarded_rules();
    r.session_allow_minutes = 10;
    r.allow_for_session("start_process", &json!({"command": "git status"}), 100);
    assert_eq!(
        r.decide_at(START, &json!({"command": "git log"}), 200),
        Decision::Session
    );
    assert_eq!(
        r.decide_at(START, &json!({"command": "npm test"}), 200),
        Decision::AskFirst
    );
}

#[test]
fn every_tool_has_a_twin_and_nothing_else_does() {
    for t in TOOLS {
        assert!(twin(t).is_some(), "{t}");
        assert!(t.starts_with(PREFIX));
    }
    for t in [
        "start_process",
        "job_",
        "job_run",
        "Job_start",
        "job_start ",
    ] {
        assert_eq!(twin(t), None, "{t}");
    }
    let names: Vec<String> = tool_defs().into_iter().map(|d| d.name).collect();
    assert_eq!(names, TOOLS);
}

#[test]
fn the_dialog_shows_what_a_job_runs() {
    use crate::prompt::{summarize, summary_keys, Need};
    let s = summarize(
        START,
        &json!({"command": "rm -rf ~/x", "shell": "/bin/bash"}),
    );
    assert!(s.contains("rm -rf ~/x") && s.contains("/bin/bash"), "{s}");
    assert!(summarize(CANCEL, &json!({"job_id": "j_abc"})).contains("j_abc"));
    // Each key the dialog reads is in the tool's own schema.
    for def in tool_defs() {
        let required: Vec<&str> = def.input_schema["required"]
            .as_array()
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for (key, need) in summary_keys(&def.name) {
            assert!(
                def.input_schema["properties"].get(*key).is_some(),
                "{}: {key}",
                def.name
            );
            if *need == Need::Required {
                assert!(required.contains(key), "{}: {key}", def.name);
            }
        }
    }
}

// ---- Output ----

#[test]
fn output_keeps_its_last_bytes_and_counts_the_rest() {
    let mut o = Output::default();
    o.push(&vec![b'a'; BUFFER_CAP]);
    o.push(b"tail");
    assert_eq!(o.total(), BUFFER_CAP as u64 + 4);
    assert_eq!(o.dropped, 4);
    // Before the kept part: read from where it starts.
    let (from, bytes) = o.read(0, 10);
    assert_eq!(from, 4);
    assert_eq!(bytes, b"aaaaaaaaaa");
    let (from, bytes) = o.read(o.total() - 4, MAX_READ);
    assert_eq!((from, bytes.as_slice()), (o.total() - 4, &b"tail"[..]));
    // Past the end: nothing.
    let (from, bytes) = o.read(u64::MAX, 10);
    assert_eq!((from, bytes.len()), (o.total(), 0));
}

#[test]
fn a_read_never_ends_in_the_middle_of_a_character() {
    let mut o = Output::default();
    o.push("aé".as_bytes()); // 'é' is 2 bytes
    let (_, b) = o.read(0, 2);
    assert_eq!(b, b"a");
    let (_, b) = o.read(0, 3);
    assert_eq!(b, "aé".as_bytes());
    // Not UTF-8 at all: returned as is.
    let mut o = Output::default();
    o.push(&[0xff, 0xfe, 0xfd]);
    assert_eq!(o.read(0, 2).1, vec![0xff, 0xfe]);
}

// ---- Running jobs ----

#[tokio::test(flavor = "multi_thread")]
async fn a_job_runs_and_reports_its_output_and_exit_code() {
    let j = jobs();
    let out = start(&j, "printf 'hello '; printf 'err' >&2; exit 3", 10).await;
    let h = head(&out);
    let id = h["job_id"].as_str().unwrap().to_string();
    assert!(id.starts_with("j_") && id.len() == 18, "{id}");
    let h = ended(&j, &id).await;
    assert_eq!(h["state"], "exited");
    assert_eq!(h["exit_code"], 3);
    let all = body(&output(&j, &id, 0, 0).await);
    assert!(all.contains("hello") && all.contains("err"), "{all:?}");
    assert_eq!(h["next_offset"], all.len() as u64);
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_the_same_offset_again_gives_the_same_bytes() {
    let j = jobs();
    let h = head(&start(&j, "echo one; sleep 1; echo two", 0).await);
    let id = h["job_id"].as_str().unwrap().to_string();
    ended(&j, &id).await;
    let first = output(&j, &id, 0, 0).await;
    let again = output(&j, &id, 0, 0).await;
    assert_eq!(body(&first), "one\ntwo\n");
    assert_eq!(body(&first), body(&again));
    // From next_offset of a partial read: only what came after.
    let rest = output(&j, &id, 4, 0).await;
    assert_eq!(body(&rest), "two\n");
    assert_eq!(head(&rest)["more_output"], false);
}

/// The job belongs to vrelay, not to the call that started it: the call
/// ends (as one does when the relay connection drops), the job runs on,
/// and a later call finds its output.
#[tokio::test(flavor = "multi_thread")]
async fn a_job_outlives_the_call_that_started_it() {
    let j = jobs();
    let tools = WithJobs::new(Arc::new(NoTools), j.clone());
    let started = tools
        .call(
            START,
            json!({"command": "sleep 1; echo done", "wait_seconds": 0}),
            Instant::now() + Duration::from_secs(5),
            yes(),
        )
        .await
        .unwrap();
    let id = head(&started)["job_id"].as_str().unwrap().to_string();
    assert_eq!(head(&started)["state"], "running");
    drop(tools);
    // A new call, as after a reconnect.
    let tools = WithJobs::new(Arc::new(NoTools), j.clone());
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let out = tools
            .call(
                OUTPUT,
                json!({"job_id": id, "wait_seconds": 2}),
                soon(),
                yes(),
            )
            .await
            .unwrap();
        if head(&out)["state"] == "exited" {
            assert_eq!(body(&out), "done\n");
            break;
        }
        assert!(Instant::now() < end);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_no_longer_wanted_starts_nothing() {
    let j = jobs();
    let none = j
        .run(
            START,
            &json!({"command": "echo hi"}),
            soon(),
            Arc::new(|| false),
        )
        .await;
    assert!(none.is_none());
    assert!(j.list().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_stops_the_job_and_what_it_started() {
    let j = jobs();
    let h = head(&start(&j, "sleep 60 & echo $!; sleep 60", 1).await);
    let id = h["job_id"].as_str().unwrap().to_string();
    let child: i32 = body(&output(&j, &id, 0, 5).await).trim().parse().unwrap();
    assert!(pid_alive(child));
    let out = j
        .run(CANCEL, &json!({"job_id": id}), soon(), yes())
        .await
        .unwrap();
    let h = head(&out);
    assert_eq!(h["state"], "stopped", "{h}");
    assert_eq!(h["reason"], "stopped with job_cancel");
    // The background child is gone too (allow a moment to be reaped).
    let end = Instant::now() + Duration::from_secs(5);
    while pid_alive(child) && !is_zombie(child) {
        assert!(Instant::now() < end, "child {child} survived the cancel");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A killed process stays a zombie until its parent (here the shell,
/// already gone, so init) reaps it.
fn is_zombie(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .map(|s| {
            s.rsplit(')')
                .next()
                .unwrap_or("")
                .trim_start()
                .starts_with('Z')
        })
        .unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread")]
async fn kill_all_now_ends_every_running_job() {
    let j = jobs();
    let a = head(&start(&j, "sleep 60", 0).await)["job_id"]
        .as_str()
        .unwrap()
        .to_string();
    j.kill_all_now();
    let h = ended(&j, &a).await;
    assert_eq!(h["state"], "stopped");
    assert_eq!(h["reason"], "vrelay stopped");
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_ids_get_one_answer() {
    let j = jobs();
    for tool in [OUTPUT, CANCEL] {
        let out = j
            .run(
                tool,
                &json!({"job_id": "j_0000000000000000"}),
                soon(),
                yes(),
            )
            .await
            .unwrap();
        assert!(out.is_error);
        assert_eq!(out.content[0]["text"], UNKNOWN_JOB);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_arguments_are_refused_before_anything_runs() {
    let j = jobs();
    for args in [
        json!({}),
        json!({"command": "  "}),
        json!({"command": "ls", "wait_seconds": 31}),
        json!({"command": "ls", "shell": 5}),
    ] {
        let out = j.run(START, &args, soon(), yes()).await.unwrap();
        assert!(out.is_error, "{args}");
    }
    assert!(j.list().is_empty());
    let out = j
        .run(
            OUTPUT,
            &json!({"job_id": "j_1", "offset": -1}),
            soon(),
            yes(),
        )
        .await
        .unwrap();
    assert!(out.is_error);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_that_does_not_exist_is_reported_not_hidden() {
    let j = jobs();
    let out = j
        .run(
            START,
            &json!({"command": "ls", "shell": "/nonexistent/shell", "wait_seconds": 0}),
            soon(),
            yes(),
        )
        .await
        .unwrap();
    let h = head(&out);
    assert_eq!(h["state"], "failed_to_start");
    assert!(h["reason"].as_str().unwrap().contains("/nonexistent/shell"));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_more_than_max_running_at_once() {
    let j = jobs();
    for _ in 0..MAX_RUNNING {
        assert!(j.start("sleep 60", None).is_ok());
    }
    let err = j.start("sleep 60", None).unwrap_err();
    assert!(err.contains("running already"), "{err}");
    j.kill_all_now();
}

#[tokio::test(flavor = "multi_thread")]
async fn finished_jobs_expire_and_long_ones_are_stopped() {
    let t = Arc::new(AtomicU64::new(1_000));
    let j = jobs_at(t.clone());
    let quick = j.start("true", None).unwrap();
    let slow = j.start("sleep 60", None).unwrap();
    ended(&j, &quick).await;
    // Kept for its hour, then gone.
    t.store(1_000 + KEEP_FINISHED_SECS - 1, Ordering::SeqCst);
    j.sweep();
    assert!(j.report(&quick, 0).is_some());
    t.store(1_000 + KEEP_FINISHED_SECS + 5, Ordering::SeqCst);
    j.sweep();
    assert!(j.report(&quick, 0).is_none());
    // Still running past its limit: stopped, with the reason.
    t.store(1_000 + MAX_RUNTIME_SECS, Ordering::SeqCst);
    j.sweep();
    let h = ended(&j, &slow).await;
    assert_eq!(h["state"], "stopped");
    assert!(h["reason"].as_str().unwrap().contains("ran longer"), "{h}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_oldest_finished_job_makes_room() {
    let t = Arc::new(AtomicU64::new(1_000));
    let j = jobs_at(t.clone());
    let mut ids = Vec::new();
    for i in 0..MAX_KEPT {
        t.store(1_000 + i as u64, Ordering::SeqCst);
        let id = j.start("true", None).unwrap();
        ended(&j, &id).await;
        ids.push(id);
    }
    j.start("true", None).unwrap();
    assert!(j.report(&ids[0], 0).is_none(), "the oldest was kept");
    assert!(j.report(&ids[1], 0).is_some());
    assert_eq!(j.list().len(), MAX_KEPT);
}

#[tokio::test(flavor = "multi_thread")]
async fn big_output_is_capped_and_says_what_was_dropped() {
    let j = jobs();
    // 1.5 MiB of output.
    let h = head(&start(&j, "head -c 1572864 /dev/zero | tr '\\0' x", 0).await);
    let id = h["job_id"].as_str().unwrap().to_string();
    let h = ended(&j, &id).await;
    assert_eq!(h["output_bytes"], 1_572_864);
    let out = output(&j, &id, 0, 0).await;
    let h = head(&out);
    assert_eq!(h["output_dropped_before"], 1_572_864 - BUFFER_CAP as u64);
    assert_eq!(h["offset"], 1_572_864 - BUFFER_CAP as u64);
    assert!(h["note"].as_str().unwrap().contains("no longer kept"));
    assert_eq!(body(&out).len(), MAX_READ);
    assert_eq!(h["more_output"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_tools_pass_through_and_unknown_job_names_are_refused() {
    let inner = Arc::new(NoTools);
    let tools = WithJobs::new(inner, jobs());
    let listed: Vec<String> = tools.list().await.into_iter().map(|t| t.name).collect();
    assert!(listed.iter().any(|n| n == START));
    let out = tools
        .call("job_run", json!({"command": "ls"}), soon(), yes())
        .await
        .unwrap();
    assert!(out.is_error);
    assert!(out.content[0]["text"]
        .as_str()
        .unwrap()
        .contains("not a job tool"));
    let passed = tools
        .call("read_file", json!({}), soon(), yes())
        .await
        .unwrap();
    assert_eq!(passed.content[0]["text"], "inner");
}
