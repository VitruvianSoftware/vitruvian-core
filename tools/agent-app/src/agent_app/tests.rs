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

//! Unit tests for agent_app: the argument rules, the encodings and the jq
//! programs.

use super::jq::{self, Prog};
use super::*;
use vitruvian_jq::{compact, parse_one, Value};

fn v(args: &[&str]) -> Vec<Vec<u8>> {
    args.iter().map(|a| a.as_bytes().to_vec()).collect()
}

fn msg(r: Refusal) -> String {
    String::from_utf8(r.0).unwrap()
}

#[test]
fn b64url_is_unpadded_url_safe_base64() {
    assert_eq!(b64url(b""), b"");
    assert_eq!(b64url(b"f"), b"Zg");
    assert_eq!(b64url(b"fo"), b"Zm8");
    assert_eq!(b64url(b"foo"), b"Zm9v");
    assert_eq!(b64url(&[0xfb, 0xff, 0xbf]), b"-_-_");
    assert_eq!(
        b64url(br#"{"alg":"RS256","typ":"JWT"}"#),
        b"eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9"
    );
}

#[test]
fn take_agent_reads_a_leading_agent_flag_only() {
    let a = v(&["--agent", "beacon", "12"]);
    let (who, rest) = take_agent(&a).unwrap();
    assert_eq!(who, b"beacon");
    assert_eq!(rest, &a[2..]);
    assert!(take_agent(&v(&["--agent"])).is_none());
    assert!(take_agent(&v(&["--agent", ""])).is_none());
    let a = v(&["12", "--agent", "beacon"]);
    assert_eq!(take_agent(&a).unwrap().1, &a[..]);
}

#[test]
fn need_target_refuses_missing_and_flag_shaped() {
    assert!(need_target("pr", "u", b"12").is_ok());
    assert_eq!(
        msg(need_target("pr", "u", b"").unwrap_err()),
        "usage: u   (missing <pr>)"
    );
    assert!(need_target("pr", "u", b"--title").is_err());
}

#[test]
fn has_body_spellings() {
    for a in [
        "--body",
        "--body=",
        "-b",
        "-bx",
        "--body-file",
        "--body-file=f",
        "-F",
        "-Ff",
    ] {
        assert!(has_body(&v(&[a])), "{}", a);
    }
    for a in ["--bodyx", "--body-filex", "b", "-x"] {
        assert!(!has_body(&v(&[a])), "{}", a);
    }
}

#[test]
fn review_rules() {
    let u = "U";
    assert!(review_args(u, &v(&["--approve"])).is_ok());
    assert!(review_args(u, &v(&["-ab", "LGTM"])).is_ok());
    assert!(review_args(u, &v(&["--body", "--approve", "--comment"])).is_ok());
    assert!(msg(review_args(u, &v(&[])).unwrap_err()).contains("pass one of"));
    assert!(msg(review_args(u, &v(&["-ac", "-b", "x"])).unwrap_err()).contains("pass one of"));
    assert!(msg(review_args(u, &v(&["-r"])).unwrap_err()).contains("give the body"));
    assert_eq!(
        msg(review_args(u, &v(&["--approve", "--body"])).unwrap_err()),
        "usage: U"
    );
    assert!(msg(review_args(u, &v(&["-aw"])).unwrap_err())
        .starts_with("refusing -aw: it opens a browser"));
    assert!(review_args(u, &v(&["--approve", "-R", "o/r"])).is_ok());
}

#[test]
fn enqueue_rules() {
    assert_eq!(enqueue_args(&v(&["12"])).unwrap(), Enqueue::default());
    let e = enqueue_args(&v(&["12", "-sd"])).unwrap();
    assert!(e.method && !e.auto);
    let e = enqueue_args(&v(&["12", "--subject", "-m"])).unwrap();
    assert!(!e.method);
    let e = enqueue_args(&v(&["12", "-Ro/r", "--auto"])).unwrap();
    assert_eq!(e.repo, Some(b"o/r".to_vec()));
    assert!(e.auto);
    let e = enqueue_args(&v(&["12", "--repo", "a/b", "--repo=c/d"])).unwrap();
    assert_eq!(e.repo, Some(b"c/d".to_vec()));
    for bad in [
        "--admin",
        "--admin=true",
        "--rebase",
        "-m",
        "-sm",
        "-dr",
        "--disable-auto",
        "--merge=x",
    ] {
        assert!(enqueue_args(&v(&["12", bad])).is_err(), "{}", bad);
    }
    assert!(msg(enqueue_args(&v(&["--admin"])).unwrap_err()).contains("break-glass"));
    // -t ends the cluster: its value is -r, not a rebase.
    assert!(enqueue_args(&v(&["12", "-t", "-r"])).is_ok());
}

#[test]
fn hold_args_rules() {
    let h = hold_args("u", true, &v(&["--reason", "r", "-R", "o/r"])).unwrap();
    assert_eq!(h.reason, b"r");
    assert_eq!(h.repo, Some(b"o/r".to_vec()));
    assert_eq!(
        hold_args("u", true, &v(&["--reason=x"])).unwrap().reason,
        b"x"
    );
    assert_eq!(
        msg(hold_args("u", true, &v(&["--reason"])).unwrap_err()),
        "usage: u"
    );
    assert_eq!(
        msg(hold_args("u", false, &v(&["--reason", "r"])).unwrap_err()),
        "usage: u   (unexpected '--reason')"
    );
    assert!(hold_args("u", true, &v(&["--label", "x"])).is_err());
}

#[test]
fn hold_force_needs_a_reason_and_is_pr_hold_only() {
    let h = hold_args("u", true, &v(&["--force", "--reason", "bad change"])).unwrap();
    assert!(h.force);
    assert_eq!(h.reason, b"bad change");
    assert!(!hold_args("u", true, &v(&["--reason", "r"])).unwrap().force);
    assert!(
        msg(hold_args("u", true, &v(&["--force"])).unwrap_err()).contains("--force needs --reason")
    );
    assert!(
        msg(hold_args("u", true, &v(&["--force", "--reason="])).unwrap_err())
            .contains("--force needs --reason")
    );
    assert_eq!(
        msg(hold_args("u", false, &v(&["--force"])).unwrap_err()),
        "usage: u   (unexpected '--force')"
    );
}

/// QUEUE_QUERY's answer for PR `number`, with the queue as (position, state,
/// pr) and `checks` as the contexts on the PR's own merge-group commit.
fn queue_answer_checks(
    number: u64,
    entries: &[(u64, &str, u64)],
    checks: serde_json::Value,
) -> Vec<u8> {
    let nodes: Vec<serde_json::Value> = entries
        .iter()
        .map(|(p, s, n)| {
            serde_json::json!({"position": p, "state": s, "pullRequest": {"number": n}})
        })
        .collect();
    let own = entries
        .iter()
        .find(|e| e.2 == number)
        .map(|(p, s, _)| {
            serde_json::json!({"position": p, "state": s,
                "headCommit": {"statusCheckRollup": {"contexts": {"nodes": checks}}}})
        })
        .unwrap_or(serde_json::Value::Null);
    serde_json::to_vec(&serde_json::json!({"data": {"node": {
        "number": number,
        "mergeQueueEntry": own,
        "mergeQueue": {"entries": {"totalCount": entries.len(), "nodes": nodes}}
    }}}))
    .unwrap()
}

fn queue_answer(number: u64, entries: &[(u64, &str, u64)]) -> Vec<u8> {
    queue_answer_checks(number, entries, serde_json::json!([]))
}

/// A head still waiting on its checks (as on 2026-12-17, when it waited 80
/// minutes for a hosted Mac), with healthy entries behind it.
const PENDING_HEAD: &[(u64, &str, u64)] = &[
    (1, "AWAITING_CHECKS", 101),
    (2, "AWAITING_CHECKS", 102),
    (3, "QUEUED", 103),
    (4, "QUEUED", 104),
];

#[test]
fn dequeue_guard_refuses_a_healthy_pr_waiting_behind_the_head() {
    let d = dequeue_check(&queue_answer(102, PENDING_HEAD)).unwrap();
    assert_eq!(
        d,
        Dequeue::Behind {
            position: 2,
            state: "AWAITING_CHECKS".into(),
            behind: 2,
            total: 4
        }
    );
    assert!(!d.allowed());
    let hint = dequeue_hint(b"102", b"pr-hold");
    let m = String::from_utf8(dequeue_refusal(b"102", &d, b"nothing was changed", &hint)).unwrap();
    assert!(
        m.starts_with("102 is at position 2 of 4 in the merge queue (AWAITING_CHECKS)"),
        "{m}"
    );
    assert!(m.contains("rebuild every merge group behind it (2)"), "{m}");
    assert!(
        m.contains("Let the queue decide; nothing was changed."),
        "{m}"
    );
    // The fix advice comes first, then the command's own override.
    let advice = m.find(DEQUEUE_ADVICE).expect(&m);
    let force = m.find("pr-hold 102 --force --reason").expect(&m);
    assert!(advice < force, "{m}");
    assert!(DEQUEUE_ADVICE.contains("let the queue land or eject it, then push a follow-up"));
    // The last entry: no group behind it, but still refused (nothing gained).
    let d = dequeue_check(&queue_answer(104, PENDING_HEAD)).unwrap();
    assert!(matches!(
        d,
        Dequeue::Behind {
            position: 4,
            behind: 0,
            ..
        }
    ));
    assert!(!d.allowed());
    // A green group behind the head is still waiting on the head.
    let q = [(1, "AWAITING_CHECKS", 1), (2, "MERGEABLE", 2)];
    assert!(!dequeue_check(&queue_answer(2, &q)).unwrap().allowed());
}

#[test]
fn dequeue_guard_allows_the_head() {
    for state in ["AWAITING_CHECKS", "LOCKED", "MERGEABLE", "UNMERGEABLE"] {
        let q = [(1, state, 101), (2, "QUEUED", 102)];
        let d = dequeue_check(&queue_answer(101, &q)).unwrap();
        assert_eq!(
            d,
            Dequeue::Head {
                state: state.into()
            }
        );
        assert!(d.allowed());
    }
}

#[test]
fn dequeue_guard_allows_a_pr_whose_own_group_is_unmergeable() {
    let q = [
        (1, "AWAITING_CHECKS", 101),
        (2, "UNMERGEABLE", 102),
        (3, "QUEUED", 103),
    ];
    let d = dequeue_check(&queue_answer(102, &q)).unwrap();
    assert_eq!(
        d,
        Dequeue::OwnGroupFailed {
            position: 2,
            why: "UNMERGEABLE".into()
        }
    );
    assert!(d.allowed());
    assert!(forced_dequeue_note(&d).is_empty());
}

#[test]
fn dequeue_guard_allows_a_failed_required_check_while_still_awaiting_checks() {
    for conclusion in ["FAILURE", "CANCELLED", "TIMED_OUT", "STARTUP_FAILURE"] {
        let checks = serde_json::json!([
            {"name": "build-test", "conclusion": null, "isRequired": true},
            {"name": "tidy-check", "conclusion": conclusion, "isRequired": true},
        ]);
        let d = dequeue_check(&queue_answer_checks(102, PENDING_HEAD, checks)).unwrap();
        assert_eq!(
            d,
            Dequeue::OwnGroupFailed {
                position: 2,
                why: format!("required check tidy-check: {conclusion}")
            }
        );
        assert!(d.allowed());
    }
    // A commit status (not a check run) that failed or errored counts too.
    for state in ["FAILURE", "ERROR"] {
        let checks =
            serde_json::json!([{"context": "ci/legacy", "state": state, "isRequired": true}]);
        let d = dequeue_check(&queue_answer_checks(102, PENDING_HEAD, checks)).unwrap();
        assert!(
            matches!(d, Dequeue::OwnGroupFailed { position: 2, .. }),
            "{d:?}"
        );
    }
}

#[test]
fn dequeue_guard_ignores_optional_pending_and_passing_checks() {
    let checks = serde_json::json!([
        {"name": "optional-lint", "conclusion": "FAILURE", "isRequired": false},
        {"name": "build-test", "conclusion": null, "isRequired": true},
        {"name": "dupcheck", "conclusion": "SUCCESS", "isRequired": true},
        {"name": "skipped", "conclusion": "SKIPPED", "isRequired": true},
        {"context": "ci/legacy", "state": "PENDING", "isRequired": true},
        {"context": "ci/other", "state": "FAILURE", "isRequired": false},
    ]);
    let d = dequeue_check(&queue_answer_checks(102, PENDING_HEAD, checks)).unwrap();
    assert!(matches!(d, Dequeue::Behind { position: 2, .. }), "{d:?}");
}

#[test]
fn dequeue_guard_allows_a_pr_not_in_the_queue() {
    let d = dequeue_check(&queue_answer(900, PENDING_HEAD)).unwrap();
    assert_eq!(d, Dequeue::NotQueued);
    assert!(d.allowed());
    // An empty queue, and a base branch with no merge queue at all.
    assert_eq!(
        dequeue_check(&queue_answer(900, &[])).unwrap(),
        Dequeue::NotQueued
    );
    let none = br#"{"data":{"node":{"number":7,"mergeQueueEntry":null,"mergeQueue":null}}}"#;
    assert_eq!(dequeue_check(none).unwrap(), Dequeue::NotQueued);
}

#[test]
fn dequeue_guard_reads_the_prs_own_entry_past_the_first_100() {
    let a = br#"{"data":{"node":{"number":7,"mergeQueueEntry":{"position":101,"state":"QUEUED"},
        "mergeQueue":{"entries":{"totalCount":103,"nodes":[]}}}}}"#;
    assert_eq!(
        dequeue_check(a).unwrap(),
        Dequeue::Behind {
            position: 101,
            state: "QUEUED".into(),
            behind: 2,
            total: 103
        }
    );
    // And from the queue's list when the PR's own field is missing.
    let b = br#"{"data":{"node":{"number":7,"mergeQueueEntry":null,
        "mergeQueue":{"entries":{"totalCount":2,"nodes":[
          {"position":1,"state":"AWAITING_CHECKS","pullRequest":{"number":5}},
          {"position":2,"state":"QUEUED","pullRequest":{"number":7}}]}}}}}"#;
    assert!(matches!(
        dequeue_check(b).unwrap(),
        Dequeue::Behind { position: 2, .. }
    ));
}

#[test]
fn dequeue_guard_reports_an_unreadable_answer() {
    assert!(dequeue_check(b"not json").is_err());
    assert!(dequeue_check(br#"{"data":{"node":null}}"#).is_err());
    assert!(dequeue_check(br#"{"errors":[{"message":"x"}]}"#).is_err());
    assert!(dequeue_check(br#"{"data":{"node":{"mergeQueue":null}}}"#).is_err());
}

#[test]
fn forced_dequeue_note_says_what_it_cost() {
    let d = dequeue_check(&queue_answer(102, PENDING_HEAD)).unwrap();
    let n = String::from_utf8(forced_dequeue_note(&d)).unwrap();
    assert!(n.contains("`--force`"), "{n}");
    assert!(n.contains("position 2 of 4 (AWAITING_CHECKS)"), "{n}");
    assert!(n.contains("rebuilds the 2 merge group(s) behind it"), "{n}");
}

#[test]
fn update_branch_args_keep_the_guards_flags_from_gh() {
    let u = update_branch_args(
        "u",
        &v(&["--rebase", "--force", "--reason", "why", "-R", "o/r"]),
    )
    .unwrap();
    assert!(u.force);
    assert_eq!(u.reason, b"why");
    assert_eq!(u.pass, v(&["--rebase", "-R", "o/r"]));
    let u = update_branch_args("u", &v(&["--force", "--reason=r"])).unwrap();
    assert_eq!((u.force, u.reason.as_slice()), (true, &b"r"[..]));
    assert_eq!(
        update_branch_args("u", &v(&["--rebase"])).unwrap().pass,
        v(&["--rebase"])
    );
    assert!(msg(update_branch_args("u", &v(&["--force"])).unwrap_err())
        .contains("--force needs --reason"));
    assert!(
        msg(update_branch_args("u", &v(&["--reason", "r"])).unwrap_err())
            .contains("--reason goes with --force")
    );
    assert_eq!(
        msg(update_branch_args("u", &v(&["--force", "--reason"])).unwrap_err()),
        "usage: u"
    );
}

#[test]
fn repo_arg_reads_every_spelling() {
    assert_eq!(
        repo_arg(&v(&["--rebase", "-R", "o/r"])),
        Some(b"o/r".to_vec())
    );
    assert_eq!(repo_arg(&v(&["--repo", "o/r"])), Some(b"o/r".to_vec()));
    assert_eq!(repo_arg(&v(&["--repo=o/r"])), Some(b"o/r".to_vec()));
    assert_eq!(repo_arg(&v(&["-Ro/r"])), Some(b"o/r".to_vec()));
    assert_eq!(repo_arg(&v(&["--rebase"])), None);
}

#[test]
fn issue_and_workflow_rules() {
    assert!(issue_args_ok("u", &v(&["-Rother/repo"])).is_err());
    assert!(issue_args_ok("u", &v(&["--web"])).is_err());
    assert!(issue_args_ok("u", &v(&["--title", "t"])).is_ok());
    assert!(workflow_args("u", &v(&["-f", "tool=github", "--ref", "main"])).is_ok());
    assert!(workflow_args("u", &v(&["--ref=main", "-fn=1", "--raw-field", "a=b"])).is_ok());
    for bad in [
        &["-F", "n=1"][..],
        &["-Fn=1"],
        &["--field", "n=@secret.txt"],
        &["--field=n=1"],
        &["--ref", "feature"][..],
        &["-rfeature"],
        &["--ref", "refs/heads/main"],
        &["-Ro/r"],
        &["--repo=o/r"],
        &["--json"],
        &["-f"],
    ] {
        assert!(workflow_args("u", &v(bad)).is_err(), "{:?}", bad);
    }
}

#[test]
fn allowlist_matches_whole_names() {
    let a = allowlist(b"# c\n\ncatalog-bump.yaml\n  delivery-drift.yaml  # x\n");
    assert_eq!(a, b"catalog-bump.yaml\ndelivery-drift.yaml");
    assert!(allowed_has(&a, b"catalog-bump.yaml"));
    assert!(!allowed_has(&a, b"catalog-bump"));
    assert!(!allowed_has(&a, b"catalog-bump.yaml.bak"));
}

#[test]
fn allowlist_entries_declare_their_input_keys() {
    let list = b"# c\ncatalog-bump.yaml id tag # inputs\n  delivery-drift.yaml  # x\n  # indented\nfoundation-proj-deploy.yaml environment business-unit allow-destructive\n";
    assert_eq!(
        allowlist(list),
        b"catalog-bump.yaml\ndelivery-drift.yaml\nfoundation-proj-deploy.yaml"
    );
    assert_eq!(
        allowlist_entry(list, b"catalog-bump.yaml"),
        Some(v(&["id", "tag"]))
    );
    assert_eq!(allowlist_entry(list, b"delivery-drift.yaml"), Some(vec![]));
    assert_eq!(allowlist_entry(list, b"catalog-bump"), None);
    assert_eq!(allowlist_entry(list, b"#"), None);
}

/// The committed list, read the way workflow-run reads it.
fn committed_list() -> Vec<u8> {
    let p = std::env::var("WORKFLOW_ALLOWLIST_TXT").expect("WORKFLOW_ALLOWLIST_TXT (set by BUILD)");
    std::fs::read(p).expect("read workflow-allowlist.txt")
}

fn inputs(wf: &str, args: &[&str]) -> Result<(), Refusal> {
    let list = committed_list();
    let declared = allowlist_entry(&list, wf.as_bytes()).expect("listed");
    workflow_inputs_ok(wf.as_bytes(), &declared, &v(args))
}

fn proj() -> Vec<Vec<u8>> {
    v(&["environment", "business-unit", "allow-destructive"])
}

#[test]
fn committed_allowlist_pins_the_foundation_entries() {
    let list = committed_list();
    assert_eq!(
        allowlist_entry(&list, b"foundation-proj-deploy.yaml"),
        Some(proj())
    );
    assert_eq!(
        allowlist_entry(&list, b"foundation-app-deploy.yaml"),
        Some(v(&["environment", "business-unit", "app-image-digests"]))
    );
    assert_eq!(
        allowlist_entry(&list, b"catalog-bump.yaml"),
        Some(v(&["id", "tag"]))
    );
    assert_eq!(allowlist_entry(&list, b"delivery-drift.yaml"), Some(vec![]));
    assert_eq!(
        allowlist_entry(&list, b"agent-app-permissions.yaml"),
        Some(vec![])
    );
    assert_eq!(
        allowlist_entry(&list, b"delivery-stripe.yaml"),
        Some(v(&["unit", "environment"]))
    );
    assert_eq!(
        allowlist_entry(&list, b"delivery-pagerduty.yaml"),
        Some(v(&["unit", "environment"]))
    );
    assert_eq!(
        allowlist_entry(&list, b"sentry-apply.yaml"),
        Some(v(&["action"]))
    );
}

#[test]
fn foundation_rerun_accepted() {
    let good: &[&[&str]] = &[
        &[
            "-f",
            "environment=development",
            "-f",
            "business-unit=business_unit_1",
            "-f",
            "allow-destructive=true",
            "--ref",
            "main",
        ],
        &[
            "-fenvironment=production",
            "--raw-field=business-unit=business_unit_2",
            "-f",
            "allow-destructive=false",
        ],
        &["-f", "environment=shared"],
    ];
    for g in good {
        assert_eq!(inputs("foundation-proj-deploy.yaml", g), Ok(()), "{:?}", g);
        assert!(workflow_args("u", &v(g)).is_ok(), "{:?}", g);
    }
    assert_eq!(
        inputs(
            "foundation-app-deploy.yaml",
            &[
                "-f",
                "environment=nonproduction",
                "-f",
                "business-unit=business_unit_2",
                "-f",
                "app-image-digests=vitruvian-tabs=ghcr.io/x@sha256:ab"
            ]
        ),
        Ok(())
    );
    assert_eq!(
        inputs(
            "catalog-bump.yaml",
            &[
                "-f",
                "id=dev.vitruvian.speaker",
                "-f",
                "tag=vitruvian-speaker-v1.20.0"
            ]
        ),
        Ok(())
    );
    assert_eq!(inputs("delivery-drift.yaml", &["--ref", "main"]), Ok(()));
}

#[test]
fn undeclared_input_key_refused() {
    for (wf, a) in [
        ("foundation-proj-deploy.yaml", "-fapp-image-digests=x=y"),
        ("foundation-proj-deploy.yaml", "-fEnvironment=production"),
        ("foundation-app-deploy.yaml", "-fextra=1"),
        ("catalog-bump.yaml", "-ftool=github"),
        ("delivery-drift.yaml", "-fid=x"),
        ("agent-app-permissions.yaml", "-fx=y"),
    ] {
        let m = msg(inputs(wf, &[a]).unwrap_err());
        assert!(m.contains("not declared"), "{} {}: {}", wf, a, m);
    }
}

#[test]
fn allow_destructive_only_for_foundation_proj_deploy() {
    // Refused on every other workflow even when its list line is edited to
    // declare the key: the rule does not trust the file.
    for wf in [
        "foundation-app-deploy.yaml",
        "catalog-bump.yaml",
        "delivery-drift.yaml",
        "other.yaml",
    ] {
        for key in [
            "allow-destructive",
            "allow_destructive",
            "Allow-Destructive",
        ] {
            let declared = v(&[key, "environment"]);
            let kv = format!("{}=true", key);
            let r = workflow_inputs_ok(wf.as_bytes(), &declared, &v(&["-f", &kv]));
            let m = msg(r.unwrap_err());
            assert!(
                m.contains("only foundation-proj-deploy.yaml"),
                "{} {}: {}",
                wf,
                key,
                m
            );
        }
    }
    // And against the committed list: app-deploy has no such input.
    let m = msg(inputs(
        "foundation-app-deploy.yaml",
        &["-f", "allow-destructive=true"],
    )
    .unwrap_err());
    assert!(m.contains("only foundation-proj-deploy.yaml"), "{}", m);
}

#[test]
fn allow_destructive_value_must_be_true_or_false() {
    for bad in ["1", "TRUE", "yes", "", "true ", "on"] {
        let kv = format!("allow-destructive={}", bad);
        let m = msg(inputs("foundation-proj-deploy.yaml", &["-f", &kv]).unwrap_err());
        assert!(m.contains("not an accepted value"), "{:?}: {}", bad, m);
    }
}

#[test]
fn working_directory_refused_for_foundation_workflows() {
    for wf in ["foundation-proj-deploy.yaml", "foundation-app-deploy.yaml"] {
        for key in [
            "working-directory",
            "working_directory",
            "Working-Directory",
        ] {
            let mut declared = proj();
            declared.push(key.as_bytes().to_vec());
            let kv = format!("{}=infrastructure/pulumi/foundation/gcp-org", key);
            let m =
                msg(workflow_inputs_ok(wf.as_bytes(), &declared, &v(&["-f", &kv])).unwrap_err());
            assert!(
                m.contains("chooses which Pulumi project"),
                "{} {}: {}",
                wf,
                key,
                m
            );
        }
        assert!(inputs(wf, &["-f", "working-directory=x"]).is_err());
    }
}

#[test]
fn foundation_leaf_values_must_name_a_real_leaf() {
    for bad in [
        "business-unit=../../gcp-org/production",
        "business-unit=business_unit_1/../../x",
        "business-unit=business_unit_",
        "business-unit=business_unit_01",
        "business-unit=",
        "environment=staging",
        "environment=../shared",
    ] {
        let m = msg(inputs("foundation-proj-deploy.yaml", &["-f", bad]).unwrap_err());
        assert!(m.contains("not an accepted value"), "{}: {}", bad, m);
    }
    assert!(business_unit_name(b"business_unit_12"));
}

#[test]
fn raw_field_inputs_are_checked_in_both_forms() {
    for (wf, a) in [
        (
            "foundation-proj-deploy.yaml",
            &["--raw-field", "working-directory=x"][..],
        ),
        (
            "foundation-proj-deploy.yaml",
            &["--raw-field=working-directory=x"],
        ),
        (
            "foundation-app-deploy.yaml",
            &["--raw-field", "allow-destructive=true"],
        ),
        (
            "foundation-app-deploy.yaml",
            &["--raw-field=allow_destructive=true"],
        ),
        (
            "foundation-proj-deploy.yaml",
            &["--raw-field", "business-unit=../x"],
        ),
        (
            "foundation-proj-deploy.yaml",
            &["--raw-field=business-unit=../x"],
        ),
    ] {
        assert!(workflow_args("u", &v(a)).is_ok(), "{:?}", a);
        assert!(inputs(wf, a).is_err(), "{} {:?}", wf, a);
    }
}

#[test]
fn foundation_app_deploy_values_must_name_a_real_leaf() {
    for bad in [
        "business-unit=../x",
        "business-unit=../../gcp-projects/business_unit_1",
        "environment=staging",
        "environment=shared",
    ] {
        let m = msg(inputs("foundation-app-deploy.yaml", &["-f", bad]).unwrap_err());
        assert!(m.contains("not an accepted value"), "{}: {}", bad, m);
    }
    for env in ["development", "nonproduction", "production"] {
        let kv = format!("environment={}", env);
        assert_eq!(
            inputs("foundation-app-deploy.yaml", &["-f", &kv]),
            Ok(()),
            "{}",
            env
        );
    }
    // The projects stage does have a shared leaf.
    assert_eq!(
        inputs("foundation-proj-deploy.yaml", &["-f", "environment=shared"]),
        Ok(())
    );
}

#[test]
fn input_given_twice_or_without_value_refused() {
    let r = inputs(
        "foundation-proj-deploy.yaml",
        &[
            "-f",
            "environment=development",
            "-f",
            "environment=production",
        ],
    );
    assert!(msg(r.unwrap_err()).contains("given twice"));
    let r = inputs("foundation-proj-deploy.yaml", &["-f", "environment"]);
    assert!(msg(r.unwrap_err()).contains("key=value"));
}

#[test]
fn non_main_ref_still_refused_with_good_inputs() {
    let ok = [
        "-f",
        "environment=development",
        "-f",
        "allow-destructive=true",
    ];
    for r in [
        &["--ref", "feature"][..],
        &["-rfeature"],
        &["--ref=refs/heads/main"],
    ] {
        let mut a: Vec<&str> = ok.to_vec();
        a.extend_from_slice(r);
        assert!(workflow_args("u", &v(&a)).is_err(), "{:?}", a);
    }
}

#[test]
fn branch_names_and_queue_branches() {
    for ok in ["old/done", "a.b_c-d", "x"] {
        assert!(plain_branch_name(ok.as_bytes()), "{}", ok);
    }
    for bad in ["", "-x", "/x", "refs/heads/x", "a..b", "x y", "é"] {
        assert!(!plain_branch_name(bad.as_bytes()), "{}", bad);
    }
    assert_eq!(
        queue_pr(b"gh-readonly-queue/main/pr-1264-ed8e62380b5893f43aa4f6696991e116f1366e42"),
        Some(b"1264".to_vec())
    );
    assert_eq!(queue_pr(b"gh-readonly-queue//pr-1-x"), None);
    assert_eq!(queue_pr(b"gh-readonly-queue/main/pr-x-1"), None);
    assert_eq!(queue_pr(b"gh-readonly-queue/main/pr-12"), None);
}

#[test]
fn awk_v_processes_escapes() {
    assert_eq!(awk_v(br"a\tb"), b"a\tb");
    assert_eq!(awk_v(br"a\\b"), br"a\b");
    assert_eq!(awk_v(br"\101"), b"A");
    assert_eq!(awk_v(br"x\q"), br"x\q");
    assert_eq!(awk_v(b"trail\\"), b"trail\\");
}

#[test]
fn arith_and_test_lt() {
    assert_eq!(arith(b"5"), 5);
    assert_eq!(arith(b"010"), 8);
    assert_eq!(arith(b"0x10"), 16);
    assert_eq!(arith(b"abc"), 0);
    assert!(test_lt(1, b"2"));
    assert!(!test_lt(2, b"2"));
    assert!(!test_lt(1, b"x"));
}

#[test]
fn constants_match_the_gates() {
    assert_eq!(HOLD_LABEL, "do-not-automerge");
    assert_eq!(RELEASE_HOLD_LABEL, "dev-deploy-red");
    assert_eq!(BETA_GATE_LABEL, "beta-not-built");
    assert!(hold_jq().contains("index(\"do-not-automerge\")"));
    assert!(USAGE.starts_with("agent-app — the API half"));
    assert!(USAGE.contains("pr-update-branch [--agent <agent>] <pr> [--rebase]"));
    assert!(USAGE.ends_with("for why per-agent Apps at all.\n\n"));
}

fn jq_out(p: &Prog, input: &str, e: bool) -> (String, String, i32) {
    let r = jq::run(p, input.as_bytes(), e);
    (
        String::from_utf8(r.stdout).unwrap(),
        String::from_utf8(r.stderr).unwrap(),
        r.status,
    )
}

#[test]
fn jq_field_with_exit_status() {
    assert_eq!(
        jq_out(&Prog::Field("token"), r#"{"token":"ghs_x"}"#, true),
        ("ghs_x\n".into(), "".into(), 0)
    );
    assert_eq!(
        jq_out(&Prog::Field("token"), r#"{"message":"Bad"}"#, true),
        ("null\n".into(), "".into(), 1)
    );
    assert_eq!(
        jq_out(&Prog::Field("token"), "", true),
        ("".into(), "".into(), 4)
    );
    assert_eq!(
        jq_out(&Prog::Field("token"), r#"{"token":false}"#, true).2,
        1
    );
    let (o, e, st) = jq_out(&Prog::Field("token"), "[1]", true);
    assert_eq!((o.as_str(), st), ("", 5));
    assert_eq!(
        e,
        "jq: error (at <stdin>:0): Cannot index array with string (\"token\")\n"
    );
    assert_eq!(
        jq_out(
            &Prog::Field("token"),
            "{\"token\":{\"b\":1,\"a\":[]}}",
            true
        )
        .0,
        "{\n  \"b\": 1,\n  \"a\": []\n}\n"
    );
    assert_eq!(
        jq_out(&Prog::Field("pem"), "{\"pem\":\"A\\nB\"}", true).0,
        "A\nB\n"
    );
}

#[test]
fn jq_programs() {
    let (o, _, st) = jq_out(
        &Prog::Convert("k.pem"),
        r#"{"id":7,"slug":"s","owner":{"login":"o"}}"#,
        false,
    );
    assert_eq!(
        (o.as_str(), st),
        ("app_id=7\nslug=s\nowner=o\nkey=k.pem\n", 0)
    );
    let (o, _, _) = jq_out(&Prog::Convert("k"), r#"{"owner":null}"#, false);
    assert_eq!(o, "app_id=null\nslug=null\nowner=null\nkey=k\n");
    let (o, _, _) = jq_out(
        &Prog::Installations,
        r#"[{"id":1,"account":{"login":"V"},"repository_selection":"all"},{"id":2}]"#,
        false,
    );
    assert_eq!(o, "installation_id=1\taccount=V\tselection=all\ninstallation_id=2\taccount=null\tselection=null\n");
    let (o, e, st) = jq_out(&Prog::Installations, "[{\"id\":1},5]", false);
    assert_eq!(o, "installation_id=1\taccount=null\tselection=null\n");
    // The last interpolation is evaluated first, as jq does.
    assert!(e.contains("Cannot index number with string (\"repository_selection\")"));
    assert_eq!(st, 5);
    let (o, _, _) = jq_out(
        &Prog::Repos,
        r#"{"repositories":[{"full_name":"a/b"},{"full_name":"c/d"}]}"#,
        false,
    );
    assert_eq!(o, "a/b\nc/d\n");
    let (_, e, st) = jq_out(&Prog::Repos, "{}", false);
    assert_eq!(
        (e.as_str(), st),
        ("jq: error (at <stdin>:0): Cannot iterate over null\n", 5)
    );
}

#[test]
fn jq_keeps_document_order_and_escapes() {
    let v = parse_one(r#"{"z":1,"a":"\u0001é\"","z":2}"#.as_bytes()).unwrap();
    assert_eq!(compact(&v), "{\"z\":2,\"a\":\"\\u0001é\\\"\"}");
    let v = parse_one(b"\"aaaaaaaaaaaaaaaaaaaaaaaaaaa\"").unwrap();
    assert_eq!(
        v.iterate().unwrap_err(),
        "Cannot iterate over string (\"aaaaaaaaaaaaaaaaaaaaaaaaaaa\")"
    );
    let v = parse_one(b"\"aaaaaaaaaaaaaaaaaaaaaaaaaaaa\"").unwrap();
    assert_eq!(
        v.iterate().unwrap_err(),
        "Cannot iterate over string (\"aaaaaaaaaaaaaaaaaaaaaaaa...\")"
    );
}

#[test]
fn jq_secret_paths_never_quote_values() {
    for prog in [
        Prog::Field("pem"),
        Prog::Field("token"),
        Prog::Convert("k.pem"),
    ] {
        for input in [
            br#""FAKE-SECRET-VALUE-1""#.as_slice(),
            br#"["FAKE-SECRET-VALUE-1"]"#.as_slice(),
            br#"{"pem":"FAKE-SECRET-VALUE-1"#.as_slice(),
        ] {
            let r = jq::run(&prog, input, true);
            assert_eq!(r.status, 5);
            assert!(
                !r.stderr_string().contains("FAKE-SECRET-VALUE-1"),
                "secret leaked in stderr: {}",
                r.stderr_string()
            );
        }
    }
}

#[test]
fn jq_errors_never_leak_secret_values() {
    let bare_url = br#""postgres://user:SECRET-MARKER-123@host/db""#.as_slice();
    let bare_short = br#""SECRET-MARKER-123""#.as_slice();
    let num = b"42".as_slice();
    let null = b"null".as_slice();
    let arr_url = br#"["postgres://user:SECRET-MARKER-123@host/db"]"#.as_slice();
    let repos_url = br#"{"repositories":"postgres://user:SECRET-MARKER-123@host/db"}"#.as_slice();
    let repos_short = br#"{"repositories":"SECRET-MARKER-123"}"#.as_slice();
    let repos_num = br#"{"repositories":42}"#.as_slice();
    let repos_null = br#"{"repositories":null}"#.as_slice();
    let repos_arr = br#"{"repositories":["postgres://user:SECRET-MARKER-123@host/db"]}"#.as_slice();
    let owner_url = br#"{"owner":"postgres://user:SECRET-MARKER-123@host/db"}"#.as_slice();

    let assert_clean = |prog: &Prog, inp: &[u8], want_status: i32| -> String {
        let r = jq::run(prog, inp, matches!(prog, Prog::Field(_)));
        let err = r.stderr_string();
        assert_eq!(
            r.status,
            want_status,
            "input={:?}, stderr={err}",
            String::from_utf8_lossy(inp)
        );
        for needle in ["SECRET-MARKER-123", "SECRET-M", "postgres://user:"] {
            assert!(
                !err.contains(needle),
                "leaked {needle:?} in stderr for {:?}: {err}",
                String::from_utf8_lossy(inp)
            );
        }
        err
    };

    for (inp, want_err) in [
        (
            bare_url,
            "jq: error (at <stdin>:0): Cannot iterate over string\n",
        ),
        (
            bare_short,
            "jq: error (at <stdin>:0): Cannot iterate over string\n",
        ),
        (
            num,
            "jq: error (at <stdin>:0): Cannot iterate over number\n",
        ),
        (null, "jq: error (at <stdin>:0): Cannot iterate over null\n"),
    ] {
        let err = assert_clean(&Prog::Installations, inp, 5);
        assert_eq!(err, want_err);
    }
    assert_clean(&Prog::Installations, arr_url, 5);

    for (inp, want_err) in [
        (
            repos_url,
            "jq: error (at <stdin>:0): Cannot iterate over string\n",
        ),
        (
            repos_short,
            "jq: error (at <stdin>:0): Cannot iterate over string\n",
        ),
        (
            repos_num,
            "jq: error (at <stdin>:0): Cannot iterate over number\n",
        ),
        (
            repos_null,
            "jq: error (at <stdin>:0): Cannot iterate over null\n",
        ),
    ] {
        let err = assert_clean(&Prog::Repos, inp, 5);
        assert_eq!(err, want_err);
    }
    for inp in [bare_url, bare_short, num, null, repos_arr] {
        assert_clean(&Prog::Repos, inp, 5);
    }

    for prog in [Prog::Field("token"), Prog::Field("pem")] {
        for inp in [bare_url, bare_short, num] {
            assert_clean(&prog, inp, 5);
        }
        assert_clean(&prog, null, 1);
    }
    for inp in [bare_url, bare_short, num, owner_url] {
        assert_clean(&Prog::Convert("k.pem"), inp, 5);
    }
    assert_clean(&Prog::Convert("k.pem"), null, 0);
}

#[test]
fn jq_line_numbers_and_parse_errors() {
    // Values counted through the character after them, as jq 1.8 does.
    let (_, e, _) = jq_out(&Prog::Field("a"), "[1]\n\n", false);
    assert_eq!(
        e,
        "jq: error (at <stdin>:1): Cannot index array with string (\"a\")\n"
    );
    let (o, e, _) = jq_out(&Prog::Field("a"), "{\"a\":1}\n\n\n[1]\n", false);
    assert_eq!(o, "1\n");
    assert!(e.starts_with("jq: error (at <stdin>:4)"));
    for (inp, want) in [
        ("{\"a\":", "Unfinished JSON term at EOF at line 1, column 5"),
        (
            "{\"a\":1} x",
            "Invalid numeric literal at EOF at line 1, column 9",
        ),
        ("nul", "Invalid literal at EOF at line 1, column 3"),
        (
            "{\"a\":1}\n\n{",
            "Unfinished JSON term at EOF at line 3, column 1",
        ),
        ("\"abc", "Unfinished string at EOF at line 1, column 4"),
    ] {
        let (_, e, st) = jq_out(&Prog::Field("token"), inp, true);
        assert_eq!(e, format!("jq: parse error: {}\n", want), "{:?}", inp);
        assert_eq!(st, 5);
    }
}

// --- branch-delete's landed gate --------------------------------------------

fn gate_scratch(name: &str) -> std::path::PathBuf {
    let d = std::path::PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(p: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"#!/bin/sh\n").unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn b(p: &std::path::Path) -> Vec<u8> {
    p.as_os_str().as_bytes().to_vec()
}

#[test]
fn landed_is_found_beside_the_program_not_in_the_checkout() {
    let d = gate_scratch("landed-sibling");
    let here = d.join("bin/tools/agent-app");
    std::fs::create_dir_all(&here).unwrap();
    let argv0 = here.join("agent-app");
    // A checkout-shaped landed.sh must never be what is picked.
    put(&d.join("checkout/tools/landed/landed.sh"), 0o755);
    assert_eq!(
        find_landed(&landed_candidates(&b(&here), &b(&argv0), b"")),
        None
    );

    // Not executable: not a gate.
    let sib = d.join("bin/tools/landed/landed");
    put(&sib, 0o644);
    assert_eq!(
        find_landed(&landed_candidates(&b(&here), &b(&argv0), b"")),
        None
    );
    put(&sib, 0o755);
    let got = find_landed(&landed_candidates(&b(&here), &b(&argv0), b"")).unwrap();
    assert_eq!(
        std::fs::canonicalize(sh::path(&got)).unwrap(),
        std::fs::canonicalize(&sib).unwrap()
    );
}

#[test]
fn landed_falls_back_to_runfiles() {
    let d = gate_scratch("landed-runfiles");
    let here = d.join("elsewhere");
    let argv0 = d.join("bin/agent-app");
    let rf = d.join("rf");
    put(&rf.join("_main/tools/landed/landed"), 0o755);
    assert_eq!(
        find_landed(&landed_candidates(&b(&here), &b(&argv0), &b(&rf))),
        Some(b(&rf.join("_main/tools/landed/landed")))
    );
    let own = d.join("bin/agent-app.runfiles/_main/tools/landed/landed");
    put(&own, 0o755);
    assert_eq!(
        find_landed(&landed_candidates(&b(&here), &b(&argv0), b"")),
        Some(b(&own))
    );
}

/// The gate is the Rust binary: it must be run directly. `bash <binary>`
/// answers "cannot execute binary file" for every branch.
#[test]
fn landed_gate_runs_the_binary_itself() {
    let bin = std::env::current_dir()
        .unwrap()
        .join(std::env::var("LANDED_BIN").expect("LANDED_BIN is set by the BUILD rule"));
    let d = gate_scratch("landed-run");
    let mut c = landed_gate(&b(&bin), b"no-such-branch-for-a-test", b"");
    c.current_dir(&d)
        .env_remove("BUILD_WORKSPACE_DIRECTORY")
        .env_remove("BUILD_WORKING_DIRECTORY")
        .env("GIT_CEILING_DIRECTORIES", &d);
    let o = c.output().expect("landed starts");
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!all.contains("cannot execute"), "{all}");
    assert_ne!(o.status.code(), Some(126), "{all}");
    // Outside a repository it cannot prove anything, so it says no.
    assert_ne!(o.status.code(), Some(0), "{all}");
}

#[test]
fn read_args_allows_reads() {
    for ok in [
        &["pr", "view", "4446", "--json", "state"][..],
        &["pr", "checks", "4446"],
        &["run", "list", "--workflow", "ci.yaml", "--limit", "5"],
        &["run", "view", "123", "--log-failed"],
        &["workflow", "list"],
        &["issue", "view", "3418"],
        &["search", "prs", "relay"],
        &["status"],
        &["api", "repos/VitruvianSoftware/vitruvian-core/rulesets"],
        &["api", "-X", "GET", "search/issues", "-f", "q=repo:x"],
        &["api", "--method=HEAD", "repos/o/r"],
        &["api", "graphql", "-f", "query={ viewer { login } }"],
    ] {
        assert!(read_args(&v(ok)).is_ok(), "{:?}", ok);
    }
}

#[test]
fn read_args_refuses_writes() {
    for bad in [
        &[][..],
        &["--repo", "x"],
        &["pr", "merge", "1"],
        &["pr", "create"],
        &["pr"],
        &["run", "rerun", "1"],
        &["workflow", "run", "x.yaml"],
        &["issue", "create", "--title", "x"],
        &["secret", "set", "X"],
        &["auth", "login"],
        &["repo", "delete", "o/r"],
        &["api", "-X", "POST", "repos/o/r/issues"],
        &["api", "--method", "delete", "repos/o/r"],
        &["api", "repos/o/r/issues", "-f", "title=x"],
        &["api", "repos/o/r", "--input", "body.json"],
        &["api", "graphql", "-f", "query=mutation { x }"],
        &["api", "graphql", "-f", "query=Mutation{x}"],
        &["api", "graphql"],
    ] {
        assert!(read_args(&v(bad)).is_err(), "{:?}", bad);
    }
}

#[test]
fn parse_alert_dismiss_validates_alert_number_kind_and_comment() {
    let valid_sec: &[&[u8]] = &[b"false_positive", b"wont_fix", b"revoked", b"used_in_tests"];
    let (n, r, c) = parse_alert_dismiss(
        "U",
        &v(&[
            "6",
            "--resolution",
            "false_positive",
            "--comment",
            "public web key",
        ]),
        b"--resolution",
        valid_sec,
    )
    .unwrap();
    assert_eq!(
        (&n[..], &r[..], &c[..]),
        (&b"6"[..], &b"false_positive"[..], &b"public web key"[..])
    );

    let (n2, r2, c2) = parse_alert_dismiss(
        "U",
        &v(&["1455", "--reason=tolerable_risk", "--comment=build only"]),
        b"--reason",
        &[b"tolerable_risk", b"not_used"],
    )
    .unwrap();
    assert_eq!(
        (&n2[..], &r2[..], &c2[..]),
        (&b"1455"[..], &b"tolerable_risk"[..], &b"build only"[..])
    );

    for bad in [
        &[][..],
        &["0", "--resolution", "false_positive", "--comment", "x"],
        &["abc", "--resolution", "false_positive", "--comment", "x"],
        &["6", "--resolution", "invalid", "--comment", "x"],
        &["6", "--resolution", "false_positive"],
        &["6", "--resolution", "false_positive", "--comment", "   "],
        &["6", "--comment", "x"],
        &[
            "6",
            "--resolution",
            "false_positive",
            "--comment",
            "x",
            "--extra",
        ],
    ] {
        assert!(
            parse_alert_dismiss("U", &v(bad), b"--resolution", valid_sec).is_err(),
            "{:?}",
            bad
        );
    }
}

// --- branch-delete --abandoned ------------------------------------------------

#[test]
fn abandoned_flag_takes_one_closed_pr_and_exactly_one_branch() {
    let a = v(&["--abandoned", "4609", "rename/x"]);
    let (pr, rest) = take_abandoned(&a).unwrap();
    assert_eq!(pr.as_deref(), Some(&b"4609"[..]));
    assert_eq!(rest, &a[2..]);

    let a = v(&["old/a", "old/b"]);
    let (pr, rest) = take_abandoned(&a).unwrap();
    assert_eq!(pr, None);
    assert_eq!(rest.len(), 2);

    for bad in [
        v(&["--abandoned"]),
        v(&["--abandoned", "rename/x"]),
        v(&["--abandoned", "#4609", "rename/x"]),
        v(&["--abandoned", "4609"]),
        v(&["--abandoned", "4609", "rename/x", "other/y"]),
    ] {
        assert!(take_abandoned(&bad).is_err(), "{:?}", bad);
    }
}

#[test]
fn abandoned_deletes_only_a_closed_prs_own_branch_at_its_last_commit() {
    let tip = "2efa60676d9991db1b606d094cb4230d0da67fe9";
    let other = "c6147a07b0000000000000000000000000000000";
    let br = b"rename/x";
    let view = |state: &str, head: &str, oid: &str, cross: &str| {
        format!("{} {} {} {}", state, head, oid, cross).into_bytes()
    };
    let refuse = |vw: Vec<u8>, now: &str| abandoned_refusal(b"4609", br, &vw, now.as_bytes());

    assert_eq!(refuse(view("CLOSED", "rename/x", tip, "false"), tip), None);

    // Merged: the landed gate's call, not this flag's.
    assert!(refuse(view("MERGED", "rename/x", tip, "false"), tip).is_some());
    // Still open.
    assert!(refuse(view("OPEN", "rename/x", tip, "false"), tip).is_some());
    // Another branch's PR cannot vouch for this one.
    assert!(refuse(view("CLOSED", "rename/y", tip, "false"), tip).is_some());
    // A fork's branch of the same name is a different branch.
    assert!(refuse(view("CLOSED", "rename/x", tip, "true"), tip).is_some());
    // Commits pushed after the PR's last one would be lost.
    let why = refuse(view("CLOSED", "rename/x", tip, "false"), other).unwrap();
    assert!(
        String::from_utf8_lossy(&why).contains("never had"),
        "{:?}",
        why
    );
    // GitHub's answer could not be read.
    assert!(refuse(Vec::new(), tip).is_some());
    assert!(refuse(b"CLOSED rename/x".to_vec(), tip).is_some());
}

#[test]
fn rewrite_pr_view_json_strips_merge_queue_entry_and_adds_id() {
    let args = v(&[
        "pr",
        "view",
        "4857",
        "--json",
        "state,mergeQueueEntry,reviewDecision,autoMergeRequest",
    ]);
    let rw = rewrite_pr_view_json_args(&args).unwrap();
    assert!(!rw.id_was_requested);
    assert_eq!(
        rw.gh_args,
        v(&[
            "pr",
            "view",
            "4857",
            "--json",
            "state,reviewDecision,autoMergeRequest,id",
        ])
    );

    // Inline --json= and --jq passthrough.
    let inline = v(&["pr", "view", "4857", "--json=mergeQueueEntry,id"]);
    let rw_inline = rewrite_pr_view_json_args(&inline).unwrap();
    assert!(rw_inline.id_was_requested);
    assert_eq!(rw_inline.gh_args, v(&["pr", "view", "4857", "--json=id"]));

    let with_jq = v(&["pr", "view", "4857", "--json", "state", "--jq", ".state"]);
    assert!(rewrite_pr_view_json_args(&with_jq).is_none());

    let unrelated_fields = v(&["pr", "view", "4857", "--json", "title,url"]);
    assert!(rewrite_pr_view_json_args(&unrelated_fields).is_none());
}

#[test]
fn enrich_pr_view_json_surfaces_merge_queue_and_ruleset_approvals() {
    let graphql = br#"{
      "data": {
        "node": {
          "mergeQueueEntry": { "position": 3, "state": "AWAITING_CHECKS" },
          "latestReviews": {
            "nodes": [
              { "author": { "login": "ipv1337" }, "state": "APPROVED" }
            ]
          }
        }
      }
    }"#;
    let enr = parse_pr_enrichment(graphql).unwrap();
    assert_eq!(
        enr.merge_queue_entry,
        Some(MergeQueueEntry {
            position: 3,
            state: "AWAITING_CHECKS".to_string(),
        })
    );
    assert_eq!(enr.approved_by, vec!["ipv1337".to_string()]);

    let gh_out = br#"{
      "id": "PR_kwDO123",
      "state": "OPEN",
      "mergeStateStatus": "UNKNOWN",
      "reviewDecision": "",
      "autoMergeRequest": null
    }"#;
    let requested = vec![
        "state".to_string(),
        "mergeStateStatus".to_string(),
        "reviewDecision".to_string(),
        "autoMergeRequest".to_string(),
    ];
    let enriched = enrich_pr_view_json(gh_out, &requested, false, Some(&enr)).unwrap();
    let v = parse_one(&enriched).unwrap();
    // Unrequested `id` is stripped, while `mergeQueueEntry` and `approvedBy` are added.
    assert_eq!(v.index("id").unwrap(), Value::Null);
    assert_eq!(
        v.index("mergeQueueEntry")
            .unwrap()
            .index("position")
            .unwrap(),
        Value::uint(3)
    );
    assert_eq!(
        v.index("mergeQueueEntry").unwrap().index("state").unwrap(),
        Value::str("AWAITING_CHECKS")
    );
    assert_eq!(
        v.index("approvedBy").unwrap(),
        Value::Array(vec![Value::str("ipv1337")])
    );
    assert!(matches!(
        v.index("reviewDecisionNote").unwrap(),
        Value::String(_)
    ));
}

#[test]
fn format_pr_status_reports_queue_and_ruleset_approvals_clearly() {
    let gh_out = br#"{
      "id": "PR_kwDO123",
      "number": 4857,
      "title": "ci(zitadel): reach Zitadel over Headscale",
      "url": "https://github.com/VitruvianSoftware/vitruvian-core/pull/4857",
      "state": "OPEN",
      "isDraft": false,
      "mergeStateStatus": "UNKNOWN",
      "reviewDecision": "",
      "autoMergeRequest": null
    }"#;
    let enr = PrEnrichment {
        merge_queue_entry: Some(MergeQueueEntry {
            position: 1,
            state: "AWAITING_CHECKS".to_string(),
        }),
        approved_by: vec!["ipv1337".to_string()],
        changes_requested_by: Vec::new(),
    };
    let text = String::from_utf8(format_pr_status(gh_out, Some(&enr)).unwrap()).unwrap();
    assert!(text.contains("PR #4857: ci(zitadel): reach Zitadel over Headscale"));
    assert!(text.contains("IN MERGE QUEUE (position 1, state AWAITING_CHECKS)"));
    assert!(text.contains("approved by ipv1337"));
    assert!(text.contains("gh reviewDecision is empty under rulesets"));
}

#[test]
fn pr_status_args_parses_repo_and_json() {
    let parsed = pr_status_args("u", &v(&["--repo", "o/r", "--json"])).unwrap();
    assert_eq!(parsed.repo, Some(b"o/r".to_vec()));
    assert!(parsed.json);
    assert!(pr_status_args("u", &v(&["--bogus"])).is_err());
}

#[test]
fn client_creds_json_keeps_id_and_secret_only() {
    let resp = br#"{"id":1,"slug":"x","client_id":"Iv23abc","client_secret":"s3cret","webhook_secret":null,"pem":"-----BEGIN RSA PRIVATE KEY-----"}"#;
    let out = super::client_creds_json(resp).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(v["client_id"], "Iv23abc");
    assert_eq!(v["client_secret"], "s3cret");
    assert!(
        v.get("webhook_secret").is_none(),
        "null webhook secret is omitted"
    );
    assert!(
        v.get("pem").is_none(),
        "the private key never lands in the creds file"
    );
}

#[test]
fn client_creds_json_rejects_a_response_without_a_secret() {
    let err = super::client_creds_json(br#"{"client_id":"Iv23abc"}"#).unwrap_err();
    assert!(err.contains("client_secret"), "{err}");
}

#[test]
fn write_client_creds_creates_0600_file_and_refuses_overwrite() {
    use std::os::unix::fs::PermissionsExt;
    let d = gate_scratch("client-creds-mode");
    let creds = d.join("out.creds.json");
    let creds_b = b(&creds);
    let resp = br#"{"client_id":"Iv23abc","client_secret":"s3cret"}"#;
    super::write_client_creds(&creds_b, resp).unwrap();
    assert_eq!(
        std::fs::metadata(&creds).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(super::write_client_creds(&creds_b, resp).is_err());
}

// --- pr view over REST (pr_view_rest.rs) -------------------------------------

mod pr_view_rest_tests {
    use super::super::is_pr_view;
    use super::super::pr_view_rest::*;
    use serde_json::json;

    fn w(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn parse_args_reads_the_flags_gh_takes() {
        let a = parse_args(&w(&[
            "7",
            "--json",
            "number, state",
            "--jq",
            ".number",
            "-R=o/r",
        ]))
        .unwrap();
        assert_eq!(a.selector.as_deref(), Some("7"));
        assert_eq!(a.json, Some(w(&["number", "state"])));
        assert_eq!(a.jq.as_deref(), Some(".number"));
        assert_eq!(a.repo.as_deref(), Some("o/r"));
        let a = parse_args(&w(&["--comments", "--repo", "o/r"])).unwrap();
        assert!(a.comments && a.selector.is_none());
        assert_eq!(
            parse_args(&w(&["--json=url"])).unwrap().json,
            Some(w(&["url"]))
        );
    }

    #[test]
    fn parse_args_refuses_what_rest_cannot_honour() {
        for (args, want) in [
            (vec!["7", "--template", "{{.title}}"], "not supported"),
            (vec!["7", "--jq", ".x"], "without specifying --json"),
            (
                vec!["7", "--json", "mergeQueueEntry"],
                "needs GitHub GraphQL",
            ),
            (
                vec!["7", "--json", "reviewDecision"],
                "needs GitHub GraphQL",
            ),
            (
                vec!["7", "--json", "nonsense"],
                "unsupported field nonsense",
            ),
            (vec!["7", "8"], "one pull request"),
            (vec!["7", "--repo"], "--repo needs a value"),
            (vec!["7", "--json="], "--json needs a value"),
        ] {
            let e = parse_args(&w(&args)).unwrap_err();
            assert!(e.contains(want), "{args:?}: {e}");
        }
    }

    #[test]
    fn every_supported_field_is_mapped() {
        let f = Fetched {
            pr: json!({}),
            reviews: Some(json!([])),
            comments: Some(json!([])),
            checks: Some(json!({"check_runs": []})),
        };
        for name in SUPPORTED {
            assert!(field(name, &f).is_ok(), "{name}");
        }
        for name in GRAPHQL_ONLY {
            assert!(!SUPPORTED.contains(name), "{name}");
        }
    }

    #[test]
    fn target_resolves_numbers_urls_and_branches() {
        let a = |s: Option<&str>| Args {
            selector: s.map(str::to_string),
            ..Default::default()
        };
        let none = || None;
        assert_eq!(
            target(&a(Some("#12")), none).unwrap(),
            Target {
                repo: None,
                sel: Selector::Number(12)
            }
        );
        assert_eq!(
            target(&a(Some("https://github.com/o/r/pull/9/files")), none).unwrap(),
            Target {
                repo: Some("o/r".into()),
                sel: Selector::Number(9)
            }
        );
        assert_eq!(
            target(&a(Some("feat/x")), none).unwrap().sel,
            Selector::Branch("feat/x".into())
        );
        assert_eq!(
            target(&a(None), || Some("here".into())).unwrap().sel,
            Selector::Branch("here".into())
        );
        assert!(target(&a(None), none).is_err());
        assert!(target(&a(Some("https://github.com/o/r/issues/9")), none).is_err());
    }

    #[test]
    fn branch_lookup_keeps_gh_placeholders_and_escapes_the_branch() {
        let t = Target {
            repo: None,
            sel: Selector::Branch("a#b c".into()),
        };
        assert_eq!(
            branch_lookup_path(&t, "a#b c"),
            "repos/{owner}/{repo}/pulls?head={owner}:a%23b%20c&state=all&per_page=1"
        );
        let t = Target {
            repo: Some("o/r".into()),
            sel: Selector::Number(1),
        };
        assert_eq!(
            branch_lookup_path(&t, "claude/x"),
            "repos/o/r/pulls?head=o:claude/x&state=all&per_page=1"
        );
    }

    fn pr() -> serde_json::Value {
        json!({
            "number": 7, "title": "t", "body": null, "state": "closed",
            "merged_at": "2026-12-01T00:00:00Z", "merge_commit_sha": "abc",
            "mergeable": null, "mergeable_state": "clean", "draft": false,
            "html_url": "https://github.com/o/r/pull/7",
            "user": {"login": "bot[bot]", "type": "Bot", "node_id": "U1"},
            "head": {"ref": "h", "sha": "s1", "repo": {"full_name": "fork/r", "owner": {"login": "fork", "node_id": "O1"}}},
            "base": {"ref": "main", "repo": {"full_name": "o/r"}},
            "auto_merge": {"enabled_by": {"login": "x"}, "merge_method": "squash",
                           "commit_title": "ct", "commit_message": "cm"},
            "labels": [{"name": "l1", "color": "fff", "description": null, "node_id": "L1"}],
            "requested_reviewers": [{"login": "rev"}],
            "requested_teams": [{"name": "Team", "slug": "team"}],
            "additions": 3, "deletions": 1
        })
    }

    #[test]
    fn fields_take_gh_names_and_shapes() {
        let f = Fetched {
            pr: pr(),
            reviews: Some(json!([
                {"user": {"login": "a"}, "state": "COMMENTED", "node_id": "R1"},
                {"user": {"login": "b"}, "state": "APPROVED", "node_id": "R2"},
                {"user": {"login": "a"}, "state": "CHANGES_REQUESTED", "node_id": "R3"},
                {"user": {"login": "c"}, "state": "PENDING", "node_id": "R4"}
            ])),
            ..Default::default()
        };
        let g = |n: &str| field(n, &f).unwrap();
        assert_eq!(g("state"), json!("MERGED"));
        assert_eq!(g("closed"), json!(true));
        assert_eq!(g("mergeable"), json!("UNKNOWN"));
        assert_eq!(g("mergeStateStatus"), json!("CLEAN"));
        assert_eq!(g("mergeCommit"), json!({"oid": "abc"}));
        assert_eq!(g("body"), json!(""));
        assert_eq!(g("isCrossRepository"), json!(true));
        assert_eq!(
            g("author"),
            json!({"id": "U1", "is_bot": true, "login": "bot[bot]"})
        );
        assert_eq!(g("autoMergeRequest")["mergeMethod"], json!("SQUASH"));
        assert_eq!(g("autoMergeRequest")["enabledBy"], json!({"login": "x"}));
        assert_eq!(
            g("reviewRequests"),
            json!([{"__typename": "User", "login": "rev"},
                   {"__typename": "Team", "name": "Team", "slug": "team"}])
        );
        let latest: Vec<_> = g("latestReviews")
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["author"]["login"].clone(), r["state"].clone()))
            .collect();
        assert_eq!(
            latest,
            vec![
                (json!("b"), json!("APPROVED")),
                (json!("a"), json!("CHANGES_REQUESTED"))
            ]
        );
        assert_eq!(g("reviews").as_array().unwrap().len(), 4);
        // Open and unmerged: OPEN, no merge commit; mergeable maps both ways.
        let mut open = pr();
        open["state"] = json!("open");
        open["merged_at"] = json!(null);
        open["mergeable"] = json!(false);
        let f = Fetched {
            pr: open,
            ..Default::default()
        };
        assert_eq!(field("state", &f).unwrap(), json!("OPEN"));
        assert_eq!(field("mergeCommit", &f).unwrap(), json!(null));
        assert_eq!(field("mergeable", &f).unwrap(), json!("CONFLICTING"));
    }

    #[test]
    fn render_json_sorts_keys_like_gh() {
        let f = Fetched {
            pr: pr(),
            ..Default::default()
        };
        let v = render_json(&w(&["url", "number", "state", "number"]), &f).unwrap();
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            r#"{"number":7,"state":"MERGED","url":"https://github.com/o/r/pull/7"}"#
        );
    }

    #[test]
    fn render_text_follows_gh_non_terminal_layout() {
        let f = Fetched {
            pr: pr(),
            reviews: Some(json!([{"user": {"login": "b"}, "state": "APPROVED"}])),
            comments: Some(
                json!([{"user": {"login": "c"}, "author_association": "MEMBER",
                                   "created_at": "t0", "body": "hi"}]),
            ),
            ..Default::default()
        };
        let t = render_text(&f);
        for want in [
            "title:\tt\n",
            "state:\tMERGED\n",
            "author:\tbot[bot]\n",
            "labels:\tl1\n",
            "reviewers:\tb (Approved), rev (Requested), team (Requested)\n",
            "number:\t7\n",
            "auto-merge:\tenabled\tsquash\n",
            "--\n\n--\nauthor:\tc\nassociation:\tmember\ncreated:\tt0\n--\nhi\n",
        ] {
            assert!(t.contains(want), "missing {want:?} in:\n{t}");
        }
    }

    #[test]
    fn only_a_refused_graphql_call_falls_back() {
        assert!(graphql_refused(
            b"HTTP 403: GitHub GraphQL is not available from Claude Code sessions; use the REST API (https://api.github.com/graphql)\n"
        ));
        assert!(!graphql_refused(b"GraphQL: Could not resolve to a PullRequest with the number of 99999. (repository.pullRequest)\n"));
        assert!(!graphql_refused(b"HTTP 403: Resource not accessible by integration (https://api.github.com/repos/o/r/pulls/1)\n"));
        assert!(!graphql_refused(
            b"HTTP 502: Bad Gateway (https://api.github.com/graphql)\n"
        ));
    }

    #[test]
    fn is_pr_view_leaves_web_to_gh() {
        let v = |s: &[&str]| s.iter().map(|x| x.as_bytes().to_vec()).collect::<Vec<_>>();
        assert!(is_pr_view(&v(&["pr", "view", "1"])));
        assert!(is_pr_view(&v(&["pr", "view"])));
        assert!(!is_pr_view(&v(&["pr", "view", "1", "--web"])));
        assert!(!is_pr_view(&v(&["pr", "list"])));
    }
}
